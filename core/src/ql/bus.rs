//! What the 68008's plugged into: memory, the ZX8301 that draws it and holds
//! the processor up while it does, and the ZX8302 with everything else behind it.

use super::ipc::Ipc;
use super::mdv::Microdrives;
use crate::computer::{Input, Picture, Printed, Printer, Sound, Watch, INPUT, JOYSTICK, OUTPUT_RATE, rgb};
use crate::keys::Typist;
use crate::m68k;
use crate::state::{State, Sync};
use crate::sync_fields;

pub const HZ: u64 = 7_500_000;
pub const LINE: u64 = 480;
pub const LINES: u32 = 312;
pub const FRAME: u64 = LINE * LINES as u64;
/// The frame interrupt's this many lines before the picture.
const ABOVE: u32 = 32;
pub const SPACE: usize = 0x10_0000;
pub const RAM: usize = 0x2_0000;
/// The border that's shown round the 512 by 256 the ZX8301 draws. It's always black.
pub const LEFT: usize = 32;
const TOP: usize = 16;

/// Pending interrupts, as the ZX8302 has them.
pub const GAP: u8 = 1;
pub const TRANSMIT: u8 = 4;
pub const FRAME_INTERRUPT: u8 = 8;

/// mc_stat.
pub const BLANK: u8 = 2;
pub const MODE_8: u8 = 8;
pub const SECOND_SCREEN: u8 = 0x80;

const fn colours() -> [u32; 8] {
    let mut c = [0; 8];
    let mut i = 0;
    while i < 8 {
        c[i] = rgb(if i & 2 != 0 { 255 } else { 0 }, if i & 4 != 0 { 255 } else { 0 }, if i & 1 != 0 { 255 } else { 0 });
        i += 1;
    }
    c
}
/// Green, red and blue, from the top bit down.
const COLOURS: [u32; 8] = colours();
/// Mode 4's: black, red, green, white.
const FOUR: [u32; 4] = [COLOURS[0], COLOURS[2], COLOURS[4], COLOURS[7]];

/// How long an access has to wait for the ZX8301, by where in the line it
/// starts: reads then writes, off the picture then on it. A line's 40 turns of 12
/// clocks; in 32 of them it fetches the picture (or in 8, off the picture, refreshes the memory)
/// and leaves the processor just the first clock to get in.
static WAITS: [[[u8; LINE as usize]; 2]; 2] = waits();
const fn waits() -> [[[u8; LINE as usize]; 2]; 2] {
    let mut w = [[[0; LINE as usize]; 2]; 2];
    let mut i = 0;
    while i < 4 * LINE as usize {
        let (at, on, write) = (i % LINE as usize, i / LINE as usize % 2, i / LINE as usize / 2);
        let busy = if on == 1 { 32 } else { 8 };
        let asked = at + 2;
        let mut t = asked + write;
        while t / 12 % 40 < busy && t % 12 != 0 {
            t += 1;
        }
        w[write][on][at] = (t - asked) as u8;
        i += 1;
    }
    w
}

/// The ZX8302's own registers.
#[derive(Default)]
pub struct Zx8302 {
    /// Seconds since 1961 began, when `clock_at` was the time.
    pub clock: u32,
    pub clock_at: u64,
    pub tctrl: u8,
    pub mctrl: u8,
    /// Which of transmit, IPC and gap may interrupt: bits 7 to 5.
    pub mask: u8,
    pub pending: u8,
    pub tdata: u8,
    pub full: bool,
    /// When the serial port next takes a byte: u64::MAX if there isn't one.
    pub send_at: u64,
    free_at: u64,
    /// The gap line, once masked: an interrupt's its rising edge.
    gap: bool,
    pub net_in: bool,
    pub sent: u64,
}
sync_fields!(Zx8302 { clock, clock_at, tctrl, mctrl, mask, pending, tdata, full, send_at, free_at, gap, net_in, sent });

impl Zx8302 {
    fn half_bit(&self) -> u64 {
        HZ / 2 / [19200, 9600, 4800, 2400, 1200, 600, 300, 75][self.tctrl as usize & 7]
    }
    pub fn baud(&self) -> u32 {
        [19200, 9600, 4800, 2400, 1200, 600, 300, 75][self.tctrl as usize & 7]
    }
    pub fn seconds(&self, now: u64) -> u32 {
        self.clock.wrapping_add(((now - self.clock_at) / HZ) as u32)
    }
    pub fn net_out(&self) -> bool {
        self.tctrl & 0x98 == 0x98
    }
}

pub struct Bus {
    /// Everything the processor can address, ROM and all.
    pub mem: Vec<u8>,
    pub ram_top: usize,
    pub now: u64,
    pub line: u32,
    pub line_start: u64,
    /// When something next happens by itself.
    pub next: u64,
    pub frames: u64,
    pub mc_stat: u8,
    pub io: Zx8302,
    pub ipc: Ipc,
    pub mdv: Microdrives,
    pub input: Input,
    pub typist: Typist,
    /// The key to press at the start screen: 1 for F1, 2 for F2 and 0 for none.
    pub start_key: u8,

    pub picture: Picture,
    pub sound: Sound,
    sound_at: u64,
    pub volume: f32,
    pub printer: Printer,
    pub watch: Option<Box<Watch>>,
}

impl Bus {
    pub fn new() -> Bus {
        Bus {
            mem: vec![0; SPACE], ram_top: RAM + 0x2_0000, now: 0, line: 0, line_start: 0, next: LINE, frames: 0, mc_stat: 0,
            io: Zx8302 { send_at: u64::MAX, ..Default::default() }, ipc: Ipc::default(), mdv: Microdrives::default(), input: [0; INPUT], typist: Typist::default(), start_key: 0,
            // (A dot's 100 ns; a square one would be 135.6, with a line as high as two of an interlaced picture's.)
            picture: Picture::new(512 + 2 * LEFT, 256 + 2 * TOP, 0.7375),
            sound: Sound::default(), sound_at: 0, volume: 1.0, printer: Printer::default(), watch: None,
        }
    }

    /// The RESET line: everything but memory and the clock.
    pub fn reset_chips(&mut self) {
        let (clock, clock_at, net_in) = (self.io.clock, self.io.clock_at, self.io.net_in);
        self.io = Zx8302 { clock, clock_at, net_in, send_at: u64::MAX, ..Default::default() };
        self.ipc.reset();
        self.mc_stat = 0;
        self.mdv.deselect();
        self.plan();
    }

    pub fn sync(&mut self, s: &mut State) {
        let mut top = self.ram_top;
        top.sync(s);
        if !(RAM..=SPACE).contains(&top) {
            return s.fail();
        }
        if top != self.ram_top {
            self.mem[RAM..].fill(0);
            self.ram_top = top;
        }
        s.bytes(&mut self.mem[RAM..top]);
        self.now.sync(s);
        self.line.sync(s);
        self.line_start.sync(s);
        self.next.sync(s);
        self.frames.sync(s);
        self.mc_stat.sync(s);
        self.io.sync(s);
        self.ipc.sync(s);
        self.mdv.sync(s);
        self.input.sync(s);
        self.typist.sync(s);
        self.start_key.sync(s);
        self.sound_at.sync(s);
        self.picture.number.sync(s);
        if self.line >= LINES || self.line_start > self.now || self.now - self.line_start > 8 * LINE || self.sound_at > self.now {
            s.fail();
        }
    }

    // MARK: Things that happen by themselves

    fn plan(&mut self) {
        self.next = (self.line_start + LINE).min(self.mdv.next).min(self.io.send_at);
    }

    #[inline(never)]
    pub fn events(&mut self) {
        while self.now >= self.next {
            let t = self.next;
            if t == self.line_start + LINE {
                self.end_line();
            }
            if t == self.mdv.next {
                self.cell();
            }
            if t == self.io.send_at {
                self.send();
            }
            self.plan();
        }
    }

    fn end_line(&mut self) {
        if (ABOVE..ABOVE + 256).contains(&self.line) {
            self.draw((self.line - ABOVE) as usize);
        }
        self.line_start += LINE;
        self.line += 1;
        self.hear(self.line_start);
        if self.line == LINES {
            self.line = 0;
            self.frames += 1;
            self.picture.number += 1;
            self.picture.ready = true;
            self.io.pending |= FRAME_INTERRUPT;
            if self.start_key != 0 && self.frames % 10 == 0 {
                self.start();
            }
            self.typist.next();
            self.keys();
        }
    }

    /// The keyboard's looked at 50 times a second, near enough as the 8049 does it.
    fn keys(&mut self) {
        let mut rows = [0; 8];
        for (i, r) in rows.iter_mut().enumerate() {
            *r = self.input[i] | self.typist.rows[i];
        }
        // The joystick ports press keys: CTL1 the cursor keys and space, CTL2 function keys.
        for (port, codes) in [[0x12, 0x17, 0x11, 0x14, 0x16], [0x00, 0x03, 0x01, 0x04, 0x05u8]].iter().enumerate() {
            let j = self.input[JOYSTICK + port];
            for (_, k) in codes.iter().enumerate().filter(|(b, _)| j >> b & 1 != 0 || *b == 4 && j & 0x20 != 0) {
                rows[*k as usize >> 4] |= 1 << (k & 7);
            }
        }
        self.ipc.scan(rows);
    }

    /// Presses F1 or F2 for someone who's put in a cartridge to run, once the ROM's asking.
    fn start(&mut self) {
        let text = self.loose_text().join("\n");
        if text.contains("F1") && text.contains("F2") {
            let k = std::mem::take(&mut self.start_key);
            self.typist.press(&[if k == 2 { 0x03 } else { 0x01 }]);
        }
    }

    /// The speaker, up to a time.
    fn hear(&mut self, to: u64) {
        const PER: f64 = OUTPUT_RATE / HZ as f64;
        while self.sound_at < to {
            let end = self.ipc.beep.next(self.sound_at).min(to).min(self.sound_at + 80);
            let v = if self.ipc.beep.level() { 0.5 * self.volume } else { 0.0 };
            if self.ipc.beep.on() {
                self.sound.levels[3] = self.sound.levels[3].max(self.volume);
            }
            self.sound.add(v, v, (end - self.sound_at) as f32, PER);
            self.sound_at = end;
            self.ipc.beep.run(end);
        }
    }

    /// A byte goes out of a serial port. The other end's always ready for one.
    fn send(&mut self) {
        self.io.send_at = u64::MAX;
        if self.io.tctrl & 0x10 != 0 {
            return;
        }
        self.io.full = false;
        // A start bit, eight and two stops.
        self.io.free_at = self.now + 22 * self.io.half_bit();
        self.io.sent += 1;
        if self.io.tctrl & 8 == 0 {
            self.printer.put(Printed::Byte(self.io.tdata));
        }
        if self.io.mask & 0x80 != 0 {
            self.io.pending |= TRANSMIT;
        }
    }

    /// A byte's worth of tape goes past a Microdrive's head.
    fn cell(&mut self) {
        let out = (self.io.full && self.io.tctrl & 0x18 == 0x10).then_some(self.io.tdata);
        if self.mdv.cell(self.io.mctrl, out) {
            self.io.full = false;
        }
        self.gap_line();
    }
    fn gap_line(&mut self) {
        let gap = self.mdv.gap && self.io.mask & 0x20 != 0;
        if gap && !self.io.gap {
            self.io.pending |= GAP;
        }
        self.io.gap = gap;
    }

    // MARK: The picture

    fn draw(&mut self, y: usize) {
        let to = (y + TOP) * self.picture.width + LEFT;
        let out = &mut self.picture.pixels[to..to + 512];
        if self.mc_stat & BLANK != 0 {
            return out.fill(COLOURS[0]);
        }
        let from = if self.mc_stat & SECOND_SCREEN != 0 { 0x28000 } else { 0x20000 } + y * 128;
        let row = &self.mem[from..from + 128];
        if self.mc_stat & MODE_8 == 0 {
            for (o, w) in out.chunks_exact_mut(8).zip(row.chunks_exact(2)) {
                for (i, p) in o.iter_mut().enumerate() {
                    *p = FOUR[((w[0] >> (7 - i) & 1) << 1 | (w[1] >> (7 - i) & 1)) as usize];
                }
            }
            return;
        }
        // A dot with its flash bit set starts flashing, to its own colour, for the
        // rest of the line or until after the next that has.
        let (mut flashing, mut to) = (false, 0);
        let hide = self.frames & 16 != 0;
        for (o, w) in out.chunks_exact_mut(8).zip(row.chunks_exact(2)) {
            for (i, p) in o.chunks_exact_mut(2).enumerate() {
                let (g, r) = (w[0] >> (6 - 2 * i), w[1] >> (6 - 2 * i));
                let c = (g & 2) << 1 | r & 3;
                let shown = if flashing && hide { to } else { c };
                if g & 1 != 0 {
                    (flashing, to) = (!flashing, c);
                }
                p.fill(COLOURS[shown as usize]);
            }
        }
    }
    pub fn draw_all(&mut self) {
        for y in 0..256 {
            self.draw(y);
        }
    }
    /// The screen's colour at a dot of 512 by 256.
    pub fn dot(&self, x: usize, y: usize) -> u8 {
        let base = if self.mc_stat & SECOND_SCREEN != 0 { 0x28000 } else { 0x20000 };
        let (g, r) = (self.mem[base + y * 128 + x / 8 * 2], self.mem[base + y * 128 + x / 8 * 2 + 1]);
        if self.mc_stat & MODE_8 == 0 {
            (g >> (7 - x % 8) & 1) << 1 | (r >> (7 - x % 8) & 1)
        } else {
            let s = 6 - x % 8 / 2 * 2;
            (g >> s & 2) << 1 | (r >> s & 3)
        }
    }

    // MARK: Registers

    fn io_read(&mut self, a: usize) -> u8 {
        if a & 0x20 == 0 {
            return (self.io.seconds(self.now) >> (8 * (3 - (a & 3)))) as u8;
        }
        match a & 3 {
            0 => self.status(),
            1 => self.interrupts(),
            _ => {
                self.mdv.ready = false;
                self.mdv.byte
            }
        }
    }
    fn status(&self) -> u8 {
        let i = &self.io;
        (self.ipc.reply as u8) << 7
            | ((self.now < self.ipc.busy_until) as u8) << 6
            | (self.mdv.gap as u8) << 3
            | (self.mdv.ready as u8) << 2
            | (i.full as u8) << 1
            | (i.net_in || i.net_out()) as u8
    }
    fn interrupts(&self) -> u8 {
        ((self.now / self.io.half_bit() & 1) as u8) << 7 | ((!self.mdv.running()) as u8) << 6 | (((self.now * 65_536 / HZ) & 1) as u8) << 5 | self.io.pending
    }
    /// A register, without reading it doing anything.
    fn io_peek(&self, a: usize) -> u8 {
        match (a & 0x20, a & 3) {
            (0, n) => (self.io.seconds(self.now) >> (8 * (3 - n))) as u8,
            (_, 0) => self.status(),
            (_, 1) => self.interrupts(),
            _ => self.mdv.byte,
        }
    }
    fn io_write(&mut self, a: usize, v: u8) {
        match a & 0x63 {
            0x63 => self.mc_stat = v,
            0x23 => {}
            r => match r & 0x23 {
                0 => (self.io.clock, self.io.clock_at) = (0, self.now),
                1 => {
                    let mut c = self.io.seconds(self.now);
                    for b in 1..5 {
                        if v >> b & 1 == 0 {
                            c = c.wrapping_add(1 << (8 * (b - 1)));
                        }
                    }
                    self.io.clock = c;
                    self.io.clock_at = self.now - (self.now - self.io.clock_at) % HZ;
                }
                2 => self.io.tctrl = v,
                3 => {
                    self.hear(self.now);
                    self.ipc.write(v, self.now, self.mdv.protected());
                }
                0x20 => {
                    self.mdv.control(self.io.mctrl, v, self.now);
                    self.io.mctrl = v;
                    self.gap_line();
                }
                0x21 => {
                    self.io.pending &= !(v & 0x1F);
                    self.io.mask = v & 0xE0;
                    let was = self.io.pending;
                    self.gap_line();
                    if v & GAP != 0 {
                        self.io.pending = was;
                    }
                }
                _ => {
                    (self.io.tdata, self.io.full) = (v, true);
                    if self.io.tctrl & 0x10 == 0 {
                        // It goes at the baud rate clock's next edge.
                        let bit = 2 * self.io.half_bit();
                        self.io.send_at = (self.now.max(self.io.free_at) / bit + 1) * bit;
                    }
                }
            },
        }
        self.plan();
    }

    // MARK: Memory

    /// Whether the ZX8301 is in the way of it: its own memory, and the chips'.
    #[inline(always)]
    fn slow(a: usize) -> bool {
        a.wrapping_sub(0x1_8000) < 0x2_8000
    }
    #[inline(always)]
    fn wait(&mut self, write: usize) {
        if self.now >= self.next {
            self.events();
        }
        let on = (ABOVE..ABOVE + 256).contains(&self.line) as usize;
        self.now += 4 + WAITS[write][on][(self.now - self.line_start) as usize] as u64;
    }
    #[inline(always)]
    fn get(&mut self, a: usize) -> u8 {
        if !Bus::slow(a) {
            self.now += 4;
            return self.mem[a];
        }
        self.wait(0);
        if a >= 0x1_C000 {
            return self.mem[a];
        }
        if self.now >= self.next {
            self.events();
        }
        self.io_read(a)
    }
    #[inline(always)]
    fn put(&mut self, a: usize, v: u8) {
        if !Bus::slow(a) {
            self.now += 4;
        } else {
            self.wait(1);
            if a < 0x1_C000 {
                if self.now >= self.next {
                    self.events();
                }
                return self.io_write(a, v);
            }
        }
        if (RAM..self.ram_top).contains(&a) {
            self.mem[a] = v;
        }
    }
    #[inline(never)]
    fn watched(&mut self, a: usize, size: u32, v: u32, write: bool) {
        let io = (0x1_8000..0x1_C000).contains(&a);
        let was = (0..size as usize).fold(0, |w, i| w << 8 | self.peek(a + i) as u32);
        let w = self.watch.as_mut().unwrap();
        let bit = if write { crate::computer::WATCH_WRITE } else { crate::computer::WATCH_READ };
        // (Any byte of it might be the one that's marked.)
        let at = (a..a + size as usize).find(|a| w.marks.get(*a).is_some_and(|m| m & bit != 0)).unwrap_or(a);
        w.note(at as u32, v, was, write, false);
        if io {
            w.note(a as u32, v, was, write, true);
        }
    }
    pub fn peek(&self, a: usize) -> u8 {
        let a = a & (SPACE - 1);
        if (0x1_8000..0x1_C000).contains(&a) { self.io_peek(a) } else { self.mem[a] }
    }
    pub fn word(&self, a: u32) -> u16 {
        (self.peek(a as usize) as u16) << 8 | self.peek(a as usize + 1) as u16
    }
    pub fn long(&self, a: u32) -> u32 {
        (self.word(a) as u32) << 16 | self.word(a.wrapping_add(2)) as u32
    }
}

const MASK: usize = SPACE - 1;

impl m68k::Bus for Bus {
    #[inline(always)]
    fn read8(&mut self, a: u32) -> u8 {
        let a = a as usize & MASK;
        let v = self.get(a);
        if self.watch.is_some() {
            self.watched(a, 1, v as u32, false);
        }
        v
    }
    #[inline(always)]
    fn read16(&mut self, a: u32) -> u16 {
        let a = a as usize & MASK;
        let v = (self.get(a) as u16) << 8 | self.get((a + 1) & MASK) as u16;
        if self.watch.is_some() {
            self.watched(a, 2, v as u32, false);
        }
        v
    }
    fn read32(&mut self, a: u32) -> u32 {
        (self.read16(a) as u32) << 16 | self.read16(a.wrapping_add(2)) as u32
    }
    #[inline(always)]
    fn write8(&mut self, a: u32, v: u8) {
        let a = a as usize & MASK;
        if self.watch.is_some() {
            self.watched(a, 1, v as u32, true);
        }
        self.put(a, v);
    }
    #[inline(always)]
    fn write16(&mut self, a: u32, v: u16) {
        let a = a as usize & MASK;
        if self.watch.is_some() {
            self.watched(a, 2, v as u32, true);
        }
        self.put(a, (v >> 8) as u8);
        self.put((a + 1) & MASK, v as u8);
    }
    fn write32(&mut self, a: u32, v: u32) {
        self.write16(a, (v >> 16) as u16);
        self.write16(a.wrapping_add(2), v as u16);
    }
    #[inline(always)]
    fn fetch(&mut self, a: u32, timed: bool) -> u16 {
        let a = a as usize & MASK;
        if !timed {
            return (self.peek(a) as u16) << 8 | self.peek(a + 1) as u16;
        }
        if !Bus::slow(a) && a < MASK {
            self.now += 8;
            return u16::from_be_bytes([self.mem[a], self.mem[a + 1]]);
        }
        (self.get(a) as u16) << 8 | self.get((a + 1) & MASK) as u16
    }
    #[inline(always)]
    fn idle(&mut self, clocks: u32) {
        self.now += clocks as u64;
    }
    #[inline(always)]
    fn ipl(&self) -> u8 {
        if self.io.pending != 0 { 2 } else { 0 }
    }
    fn reset(&mut self) {
        self.reset_chips();
    }
}

impl Bus {
    /// Switched on at a time, for a clock that never goes back.
    pub fn start_at(&mut self, now: u64) {
        (self.now, self.line_start, self.sound_at, self.next) = (now, now, now, now + LINE);
    }
}
