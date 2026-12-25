//! The ZX Spectrums, from the 16K to the +3, and what plugs into them.

mod basic;
mod computer;
pub mod files;
pub mod if1;
mod inspect;
pub mod snapshot;
pub mod video;
pub mod wd;
mod zxprinter;

pub use inspect::look;

use crate::computer::*;
use crate::fdc::Fdc;
use crate::keys::Typist;
use crate::psg::Psg;
use crate::state::{State, Sync};
use crate::tape::Deck;
use crate::z80::{self, Z80};
use crate::{sync_fields, zxbasic};
use if1::If1;
use std::sync::Arc;
use video::Video;
use wd::Wd;
use zxprinter::ZxPrinter;

pub type Rom = Arc<Vec<u8>>;

// Everything that can be paged in is in one piece of memory: eight banks of RAM,
// the add-ons' RAM, somewhere for writes to nothing to go, somewhere that's all $FF, and the ROMs.
const DISC_RAM: usize = 0x20000;
const FACE_RAM: usize = 0x22000;
/// What's in a saved state ends here.
const KEPT: usize = 0x24000;
const NOWHERE: usize = 0x24000;
const NOTHING: usize = 0x26000;
const ROM: usize = 0x28000;
const IF1_ROM: usize = 0x38000;
const DISC_ROM: usize = 0x3A000;
const FACE_ROM: usize = 0x3E000;
const CARTRIDGE: usize = 0x40000;
const SIZE: usize = 0x44000;

/// What's plugged in, besides ROMs of the user's own.
#[derive(Clone, PartialEq, Default)]
pub struct Fitted {
    /// Kempston, Sinclair 1 or 2, cursor, Fuller, or 0 for none.
    pub joysticks: [u8; 2],
    pub mouse: bool,
    pub if1: bool,
    pub zx_printer: bool,
    /// The sound chip for a 48K: 1 is a Melodik (the 128's ports), 2 a Fuller Box.
    pub ay: u8,
    /// 1 a SpecDrum, 2 a Covox.
    pub dac: u8,
    pub ula_plus: bool,
    /// 1 a +D, 2 a DISCiPLE, 3 a Beta 128.
    pub disc: u8,
    pub issue_2: bool,
}
sync_fields!(Fitted { joysticks, mouse, if1, zx_printer, ay, dac, ula_plus, disc, issue_2 });

/// The user's own ROMs, by the ids `configure` has for them.
#[derive(Clone, Default, PartialEq)]
pub struct OwnRoms {
    pub main: Option<Rom>,
    pub cartridge: Option<Rom>,
    pub multiface: Option<Rom>,
    pub beta: Option<Rom>,
}

/// What's paged in over the ROM.
#[derive(Clone, Copy, PartialEq, Default)]
#[repr(u8)]
enum Over {
    #[default]
    None,
    If1,
    Disc,
    Multiface,
}
impl Sync for Over {
    fn sync(&mut self, s: &mut State) {
        let mut n = *self as u8;
        n.sync(s);
        *self = [Over::None, Over::If1, Over::Disc, Over::Multiface][n as usize & 3];
    }
}

pub struct Settings {
    pub tape_sound: bool,
    pub fast_load: bool,
    pub fast_disc: bool,
    pub autoplay: bool,
}

pub struct Bus {
    pub model: Model,
    /// Where this frame started, and how far into it it is.
    base: u64,
    t: u32,
    mem: Vec<u8>,
    /// Where each 8K the CPU sees is in `mem`, for reading and for writing.
    map: [usize; 8],
    into: [usize; 8],
    contended: [bool; 4],
    delays: Vec<u8>,
    /// Where the screen is in `mem`.
    screen: usize,
    pub video: Video,
    pub port_7ffd: u8,
    pub port_1ffd: u8,
    pub fitted: Fitted,
    pub own: OwnRoms,
    /// The ROMs that came with it, by where they go.
    built_in: Vec<(usize, Rom)>,
    over: Over,
    /// The DISCiPLE can swap its ROM and RAM.
    swapped: bool,
    /// Something watches what's fetched, to page itself in.
    hooks: bool,
    nmi: bool,
    /// The Multiface's button's been pressed.
    pressed: bool,
    pub psg: Psg,
    dac: u8,
    /// The last thing written to port $FE.
    pub ula: u8,
    pub sound: Sound,
    sound_at: u64,
    ay_phase: u32,
    ay_out: (f32, f32),
    pub tape: Deck,
    /// Looks at the tape: when the last was, B then, and how many in a row were like a loader's.
    looked: bool,
    last_look: u64,
    last_b: u8,
    looks: u16,
    /// It was started by the program listening.
    started: bool,
    pub fdc: Fdc,
    pub wd: Wd,
    disc_control: u8,
    pub if1: If1,
    zx: ZxPrinter,
    /// The 128's RS232 port, through the sound chip.
    serial: if1::Serial,
    parallel: u8,
    pub printer: Printer,
    pub input: Input,
    pub typist: Typist,
    /// Frames to wait for BASIC, while typing.
    patience: u16,
    /// The keyboard as it's read, with joysticks that press keys.
    keys: [u8; 8],
    pub watch: Option<Box<Watch>>,
    pub settings: Settings,
}

impl Bus {
    #[inline(always)]
    pub fn now(&self) -> u64 {
        self.base + self.t as u64
    }
    fn is_128(&self) -> bool {
        !matches!(self.model, Model::Spectrum16 | Model::Spectrum48 | Model::SpectrumPlus)
    }
    fn is_plus3(&self) -> bool {
        matches!(self.model, Model::Plus2A | Model::Plus3)
    }
    fn has_ay(&self) -> bool {
        self.is_128() || self.fitted.ay > 0
    }
    /// Which of its ROMs is in: the last's always the 48K's.
    pub fn rom_page(&self) -> usize {
        match self.model {
            _ if !self.is_128() => 0,
            Model::Plus2A | Model::Plus3 => (self.port_1ffd as usize >> 1 & 2) | (self.port_7ffd as usize >> 4 & 1),
            _ => self.port_7ffd as usize >> 4 & 1,
        }
    }
    fn basic_page(&self) -> usize {
        match self.model {
            _ if !self.is_128() => 0,
            Model::Plus2A | Model::Plus3 => 3,
            _ => 1,
        }
    }
    /// The ROM itself is what's at 0, and nothing over it.
    pub fn plain_rom(&self) -> bool {
        self.over == Over::None && self.own.cartridge.is_none() && !(self.is_plus3() && self.port_1ffd & 1 != 0)
    }
    pub fn in_basic_rom(&self) -> bool {
        self.plain_rom() && self.rom_page() == self.basic_page()
    }

    fn remap(&mut self) {
        let bank = |n: usize| n * 0x4000;
        let mut quarters = [ROM + self.rom_page() * 0x4000, bank(5), bank(2), bank(if self.is_128() { self.port_7ffd as usize & 7 } else { 0 })];
        let special = self.is_plus3() && self.port_1ffd & 1 != 0;
        if special {
            quarters = [[0, 1, 2, 3], [4, 5, 6, 7], [4, 5, 6, 3], [4, 7, 6, 3]][self.port_1ffd as usize >> 1 & 3].map(bank);
        }
        for i in 0..8 {
            let q = quarters[i / 2];
            self.map[i] = q + (i & 1) * 0x2000;
            self.into[i] = if q >= ROM { NOWHERE } else { self.map[i] };
            self.contended[i / 2] = q < DISC_RAM && if self.is_plus3() { q >= bank(4) } else { q == bank(5) || self.is_128() && q & 0x4000 != 0 };
        }
        if self.model == Model::Spectrum16 {
            for i in 4..8 {
                (self.map[i], self.into[i]) = (NOTHING, NOWHERE);
            }
        }
        if !special {
            if self.own.cartridge.is_some() {
                (self.map[0], self.map[1]) = (CARTRIDGE, CARTRIDGE + 0x2000);
            }
            match self.over {
                Over::None => {}
                Over::If1 => (self.map[0], self.map[1]) = (IF1_ROM, IF1_ROM),
                Over::Disc if self.fitted.disc == 3 => (self.map[0], self.map[1]) = (DISC_ROM, DISC_ROM + 0x2000),
                Over::Disc => {
                    let (rom, ram) = if self.swapped { (1, 0) } else { (0, 1) };
                    (self.map[rom], self.map[ram]) = (DISC_ROM, DISC_RAM);
                    self.into[ram] = DISC_RAM;
                }
                Over::Multiface => {
                    (self.map[0], self.map[1]) = (FACE_ROM, FACE_RAM);
                    self.into[1] = FACE_RAM;
                }
            }
        }
        self.screen = if self.is_128() && self.port_7ffd & 8 != 0 { bank(7) } else { bank(5) };
        self.hooks = self.fitted.if1 || self.fitted.disc > 0 || self.own.multiface.is_some();
    }
    /// Puts the ROMs where they go.
    fn load_roms(&mut self) {
        self.mem[NOTHING..ROM].fill(0xFF);
        self.mem[ROM..].fill(0xFF);
        let mut put = |at: usize, r: &Rom, most: usize| {
            let n = r.len().min(most);
            self.mem[at..at + n].copy_from_slice(&r[..n]);
        };
        for (at, r) in &self.built_in {
            if match *at { ROM => true, IF1_ROM => self.fitted.if1, a => self.fitted.disc as usize == a } {
                put(if *at < 3 { DISC_ROM } else { *at }, r, 0x10000);
            }
        }
        if let Some(r) = &self.own.main {
            put(ROM, r, 0x10000);
        }
        if let (Some(r), 3) = (&self.own.beta, self.fitted.disc) {
            put(DISC_ROM, r, 0x4000);
        }
        if let Some(r) = &self.own.multiface {
            put(FACE_ROM, r, 0x2000);
        }
        if let Some(r) = &self.own.cartridge {
            put(CARTRIDGE, r, 0x4000);
        }
    }

    fn page(&mut self, o: Over) {
        if self.over != o {
            self.over = o;
            self.remap();
        }
    }
    #[inline(never)]
    fn before_fetch(&mut self, a: u16) {
        if self.pressed && a == 0x66 && self.own.multiface.is_some() {
            self.pressed = false;
            return self.page(Over::Multiface);
        }
        if self.over == Over::Multiface {
            return;
        }
        if self.fitted.if1 && matches!(a, 0x0008 | 0x1708) {
            return self.page(Over::If1);
        }
        match self.fitted.disc {
            1 if matches!(a, 0x0008 | 0x003A | 0x0066) => self.page(Over::Disc),
            2 if matches!(a, 0x0001 | 0x0008 | 0x0066 | 0x028E) => self.page(Over::Disc),
            3 if self.own.beta.is_some() => {
                if a >> 8 == 0x3D && self.in_basic_rom() {
                    self.page(Over::Disc);
                } else if a >= 0x4000 && self.over == Over::Disc {
                    self.page(Over::None);
                }
            }
            _ => {}
        }
    }

    // MARK: Time

    #[inline(always)]
    fn hold(&mut self, a: u16) {
        if self.contended[a as usize >> 14] {
            self.t += self.delays[self.t as usize] as u32;
        }
    }
    fn draw(&mut self) {
        let s = self.screen;
        self.video.draw(self.t, &self.mem[s..s + 0x1B00]);
    }
    /// The frame's over: what happens fifty times a second.
    fn end_frame(&mut self) {
        let s = self.screen;
        self.video.draw(u32::MAX, &self.mem[s..s + 0x1B00]);
        self.video.end_frame();
        self.t -= self.video.time.frame;
        self.base += self.video.time.frame as u64;
        let now = self.now();
        self.sound_to(now);
        self.tape.run(now);
        if self.typist.busy() {
            // Between lines BASIC's busy listing, and forgets keys pressed meanwhile: wait for its editor.
            // (Not for ever. In a game nothing says when it's ready.)
            let sp = self.word(0x5C3D);
            let ready = self.peek(0x5C3B) & 0x20 == 0 && (sp == 0 || self.word(sp) == 0x107F);
            if ready && self.patience > 0 {
                self.patience = 250;
            }
            if self.typist.between() && !ready && self.patience > 0 {
                self.patience -= 1;
            } else {
                self.typist.next();
            }
            self.press();
        } else if self.typist.rows != [0; 10] {
            self.typist.stop();
            self.press();
        }
        self.print(now);
        if self.started && self.tape.playing && now > self.last_look + 350_000 {
            // The program's stopped listening: the tape waits for it.
            (self.tape.playing, self.started) = (false, false);
        }
        if self.tape.heard > 0 && now > self.last_look + 350_000 {
            self.tape.heard = 0;
        }
    }
    fn print(&mut self, now: u64) {
        for s in [&mut self.serial, &mut self.if1.serial] {
            s.run(now);
            for b in std::mem::take(&mut s.out) {
                self.printer.put(Printed::Byte(b));
            }
        }
        let rows = std::mem::take(&mut self.zx.rows);
        for r in rows.chunks_exact(32) {
            self.printer.put(Printed::Dots(r.try_into().unwrap()));
        }
    }

    fn sound_to(&mut self, now: u64) {
        let per = OUTPUT_RATE / self.video.time.hz as f64;
        let ay = self.has_ay();
        let taped = self.settings.tape_sound && self.tape.running();
        let beep = if self.ula & 0x10 != 0 { 0.45 } else { 0.0 } + if self.ula & 8 != 0 { 0.09 } else { 0.0 };
        let dac = if self.fitted.dac > 0 { (self.dac as f32 - 128.0) / 256.0 } else { 0.0 };
        let steady = if self.psg.muted & 8 != 0 { 0.0 } else { beep + dac };
        while self.sound_at < now {
            let n = (now - self.sound_at).min((16 - self.ay_phase) as u64) as u32;
            self.sound_at += n as u64;
            self.ay_phase += n;
            let mut l = steady;
            if taped {
                self.tape.run(self.sound_at);
                l += if self.tape.level { 0.08 } else { 0.0 };
            }
            let (left, right) = self.ay_out;
            self.sound.add(left + l, right + l, n as f32, per);
            if self.ay_phase == 16 {
                self.ay_phase = 0;
                if ay {
                    let (a, b) = self.psg.tick();
                    self.ay_out = (a * 0.5, b * 0.5);
                }
            }
        }
        if ay {
            for i in 0..3 {
                self.sound.levels[i] = self.sound.levels[i].max(std::mem::take(&mut self.psg.levels[i]));
            }
        }
    }

    // MARK: Input

    /// Works out the keyboard's rows: what's held, what's being typed, and joysticks that are keys.
    fn press(&mut self) {
        for i in 0..8 {
            self.keys[i] = self.input[i] | self.typist.rows[i];
        }
        for n in 0..2 {
            // Up, down, left, right, fire.
            let codes: [u8; 5] = match self.fitted.joysticks[n] {
                2 => [0x41, 0x42, 0x44, 0x43, 0x40],
                3 => [0x33, 0x32, 0x30, 0x31, 0x34],
                4 => [0x43, 0x44, 0x34, 0x42, 0x40],
                _ => continue,
            };
            let j = self.input[JOYSTICK + n] | self.typist.rows[JOYSTICK + n];
            for (i, c) in codes.iter().enumerate() {
                if j >> i & 1 != 0 || i == 4 && j & 0x20 != 0 {
                    self.keys[*c as usize >> 4] |= 1 << (c & 7);
                }
            }
        }
    }
    fn joystick(&self, kind: u8) -> u8 {
        (0..2).filter(|n| self.fitted.joysticks[*n] == kind).fold(0, |v, n| v | self.input[JOYSTICK + n] | self.typist.rows[JOYSTICK + n])
    }

    fn ear(&mut self) -> bool {
        let now = self.now();
        self.sound_to(now);
        self.tape.run(now);
        self.looked = true;
        if self.tape.running() {
            return self.tape.level;
        }
        // With nothing plugged in, it hears a little of what it last said.
        match self.model {
            Model::Plus2A | Model::Plus3 => false,
            _ if self.fitted.issue_2 => self.ula & 0x18 != 0,
            _ => self.ula & 0x10 != 0,
        }
    }

    /// After an instruction that looked at the tape: is that a loader's loop? They count in B between looks.
    #[inline(never)]
    fn listen(&mut self, b: u8) {
        self.looked = false;
        let now = self.now();
        let step = b.wrapping_sub(self.last_b);
        if now - self.last_look < 500 && matches!(step, 1 | 0xFF) {
            self.looks += 1;
            if self.looks > 20 {
                self.tape.heard += 1;
                self.looks = 20;
                if self.settings.autoplay && !self.tape.playing && !self.tape.recording && self.tape.tape.is_some() && self.tape.at < self.tape.tape.as_ref().unwrap().length {
                    (self.tape.playing, self.started) = (true, true);
                }
            }
        } else if now - self.last_look > 5000 {
            self.looks = 0;
        } else if step != 0 || now - self.last_look < 500 {
            // (Nor is it one just because the ROM's look at the keyboard, which counts once, comes between a program's own.)
            self.looks = self.looks.saturating_sub(1);
            if self.looks == 0 {
                self.tape.heard = 0;
            }
        }
        (self.last_look, self.last_b) = (now, b);
    }

    // MARK: Ports

    fn port_read(&mut self, p: u16) -> u8 {
        let now = self.now();
        let low = p as u8;
        if p & 1 == 0 {
            let mut v = 0x1F;
            for (i, k) in self.keys.iter().enumerate() {
                if p >> (8 + i) & 1 == 0 {
                    v &= !k;
                }
            }
            return v & 0x1F | 0xA0 | (self.ear() as u8) << 6;
        }
        if self.own.multiface.is_some() {
            if let Some(v) = self.multiface_read(p) {
                return v;
            }
        }
        if self.fitted.if1 && !self.is_plus3() && p & 0x18 != 0x18 {
            return match p & 0x18 {
                0x10 => {
                    let v = self.if1.read_net();
                    if self.if1.net_in { self.if1.net_used = now }
                    v
                }
                8 => self.if1.read_status(),
                _ => {
                    if !self.settings.fast_disc {
                        self.t += self.if1.wait(now);
                    } else {
                        self.if1.used = now;
                    }
                    self.if1.read_data()
                }
            };
        }
        match self.fitted.disc {
            1 => match p & 0x7E {
                0x62 => return self.wd.read_status(now),
                0x6A => return self.wd.track,
                0x72 => return self.wd.sector,
                0x7A => return self.wd.read_data(now),
                0x66 => { self.page(Over::Disc); return 0xFF }
                0x76 => return 0x7F,
                _ => {}
            },
            2 => match low {
                0x1B => return self.wd.read_status(now),
                0x5B => return self.wd.track,
                0x9B => return self.wd.sector,
                0xDB => return self.wd.read_data(now),
                // Kempston's, and whether the network and printer are busy.
                0x1F => return self.kempston() | 0x20,
                0x7B => { self.swapped = false; self.remap(); return 0xFF }
                0xBB => { self.page(Over::Disc); return 0xFF }
                _ => {}
            },
            3 if self.over == Over::Disc => match low {
                0x1F => return self.wd.read_status(now),
                0x3F => return self.wd.track,
                0x5F => return self.wd.sector,
                0x7F => return self.wd.read_data(now),
                0xFF => {
                    let d = self.wd.request(now);
                    return (self.wd.interrupt as u8) << 7 | (d as u8) << 6 | 0x3F;
                }
                _ => {}
            },
            _ => {}
        }
        if self.fitted.zx_printer && p & 4 == 0 {
            return self.zx.read(now);
        }
        if self.fitted.ula_plus && p == 0xFF3B {
            return if self.video.register & 0xC0 == 0 { self.video.palette[self.video.register as usize & 63] } else { self.video.plus as u8 };
        }
        if self.fitted.mouse && p & 0x21 == 1 && low & 0xDF == 0xDF {
            return match p & 0x0500 {
                0x0000 | 0x0400 => 0xFF & !(self.input[BUTTONS] >> 1 & 1 | (self.input[BUTTONS] & 1) << 1),
                0x0100 => self.input[MOUSE_X],
                // (It counts up the screen.)
                _ => 0u8.wrapping_sub(self.input[MOUSE_Y]),
            };
        }
        if self.has_ay() && (self.is_128() || self.fitted.ay == 1) && p & 0xC002 == 0xC000 || self.is_plus3() && p & 0xC002 == 0x8000 {
            // (RS232's handshake: whatever's listening is ready.)
            return self.psg.read(if self.is_128() { 0xBF } else { 0xFF });
        }
        if self.fitted.ay == 2 && !self.is_128() {
            match low {
                0x3F => return self.psg.read(0xFF),
                _ => {}
            }
        }
        if low == 0x7F && self.fitted.joysticks.contains(&5) {
            let j = self.joystick(5);
            return !(j & 15 | (j >> 4 & 1) << 7 | (j >> 5 & 1) << 7);
        }
        if p & 0xE0 == 0 && self.fitted.joysticks.contains(&1) {
            return self.kempston();
        }
        if self.model == Model::Plus3 {
            match p & 0xF002 {
                0x2000 => return self.fdc.status(now),
                0x3000 => return self.fdc.read(now),
                _ => {}
            }
        }
        if self.is_plus3() {
            // The printer's never busy.
            return if p & 0xF002 == 0 { 0xFE } else { 0xFF };
        }
        let s = self.screen;
        self.video.floating(self.t, &self.mem[s..s + 0x1B00])
    }
    fn kempston(&self) -> u8 {
        let j = self.joystick(1);
        (j >> 3 & 1) | (j >> 2 & 1) << 1 | (j >> 1 & 1) << 2 | (j & 1) << 3 | j & 0x30
    }

    fn multiface_read(&mut self, p: u16) -> Option<u8> {
        let high = p & 0x80 != 0;
        let (mine, on) = match () {
            _ if self.is_plus3() => (p & 0x72 == 0x32, !high),
            _ if self.is_128() => (p & 0x72 == 0x32, high),
            _ => (p & 0x72 == 0x12, high),
        };
        // (A joystick read looks the same as the first one's paging out.)
        if !mine || !on && self.over != Over::Multiface {
            return None;
        }
        self.page(if on { Over::Multiface } else { Over::None });
        Some(match () {
            _ if self.is_plus3() => 0xF0 | [self.port_1ffd, 0, 0, self.port_7ffd][p as usize >> 13 & 3],
            _ if self.is_128() && on => if self.port_7ffd & 8 != 0 { 0xFF } else { 0x7F },
            _ => 0xFF,
        })
    }

    fn port_write(&mut self, p: u16, v: u8) {
        let now = self.now();
        let low = p as u8;
        if p & 1 == 0 {
            if (self.ula ^ v) & 0x18 != 0 {
                self.sound_to(now);
                if (self.ula ^ v) & 0x10 != 0 {
                    self.sound.levels[3] = 0.7;
                }
                self.tape.write(now, v & 8 != 0);
            }
            if v & 7 != self.video.border {
                self.draw();
                self.video.border = v & 7;
            }
            self.ula = v;
            return;
        }
        if self.is_plus3() {
            if p & 0xC002 == 0x4000 && self.port_7ffd & 0x20 == 0 {
                self.set_paging(v, self.port_1ffd);
            } else if p & 0xF002 == 0x1000 {
                if (self.port_1ffd ^ v) & 0x10 != 0 && v & 0x10 == 0 {
                    self.printer.put(Printed::Byte(self.parallel));
                }
                self.fdc.set_motor(now, v & 8 != 0);
                let memory = if self.port_7ffd & 0x20 == 0 { v } else { self.port_1ffd & 7 | v & !7 };
                self.set_paging(self.port_7ffd, memory);
            } else if p & 0xF002 == 0 {
                self.parallel = v;
            } else if p & 0xF002 == 0x3000 && self.model == Model::Plus3 {
                self.fdc.write(now, v);
            }
        } else if self.is_128() && p & 0x8002 == 0 && self.port_7ffd & 0x20 == 0 {
            self.set_paging(v, 0);
        }
        if (self.is_128() || self.fitted.ay == 1) && p & 0x8002 == 0x8000 {
            if p & 0x4000 != 0 {
                self.psg.selected = v;
            } else {
                self.sound_to(now);
                self.psg.write(v);
                if self.is_128() && self.psg.selected & 15 == 14 {
                    self.serial.bit = self.baud(0x5B5F) + 26;
                    self.serial.write(now, v & 8 == 0);
                }
            }
        }
        if self.fitted.ay == 2 && !self.is_128() {
            match low {
                0x3F => self.psg.selected = v,
                0x5F => {
                    self.sound_to(now);
                    self.psg.write(v);
                }
                _ => {}
            }
        }
        if self.fitted.if1 && !self.is_plus3() && p & 0x18 != 0x18 {
            match p & 0x18 {
                0x10 => {
                    self.if1.serial.bit = self.baud(0x5CC3);
                    self.if1.write_net(now, v);
                }
                8 => self.if1.write_control(now, v),
                _ => {
                    if !self.settings.fast_disc {
                        self.t += self.if1.wait(now);
                    } else {
                        self.if1.used = now;
                    }
                    self.if1.write_data(now, v);
                }
            }
        }
        match self.fitted.disc {
            1 => match p & 0x7E {
                0x62 => self.wd.write_command(now, v),
                0x6A => self.wd.track = v,
                0x72 => self.wd.sector = v,
                0x7A => self.wd.write_data(now, v),
                0x6E => {
                    (self.wd.drive, self.wd.side) = ((v & 3 == 2) as u8, v >> 7);
                    self.strobe(v);
                }
                0x66 => self.page(Over::None),
                0x76 => self.parallel = v,
                _ => {}
            },
            2 => match low {
                0x1B => self.wd.write_command(now, v),
                0x5B => self.wd.track = v,
                0x9B => self.wd.sector = v,
                0xDB => self.wd.write_data(now, v),
                0x1F => {
                    (self.wd.drive, self.wd.side) = (!v & 1, v >> 1 & 1);
                    self.strobe(v);
                }
                0x7B => {
                    self.swapped = true;
                    self.remap();
                }
                0xBB => self.page(Over::None),
                0xFB => self.parallel = v,
                _ => {}
            },
            3 if self.over == Over::Disc => match low {
                0x1F => self.wd.write_command(now, v),
                0x3F => self.wd.track = v,
                0x5F => self.wd.sector = v,
                0x7F => self.wd.write_data(now, v),
                0xFF => (self.wd.drive, self.wd.side) = (v & 1, !v >> 4 & 1),
                _ => {}
            },
            _ => {}
        }
        if self.fitted.zx_printer && p & 4 == 0 {
            self.zx.write(now, v);
        }
        if self.fitted.dac > 0 && low == if self.fitted.dac == 1 { 0xDF } else { 0xFB } {
            self.sound_to(now);
            self.dac = v;
            self.sound.levels[3] = 0.7;
        }
        if self.fitted.ula_plus {
            if p == 0xBF3B {
                self.video.register = v;
            } else if p == 0xFF3B {
                self.draw();
                if self.video.register & 0xC0 == 0 {
                    self.video.palette[self.video.register as usize & 63] = v;
                } else if self.video.register & 0xC0 == 0x40 {
                    self.video.plus = v & 1 != 0;
                }
                self.video.recolour();
            }
        }
    }
    /// The disc interfaces' printer ports.
    fn strobe(&mut self, v: u8) {
        if self.disc_control & 0x40 != 0 && v & 0x40 == 0 {
            self.printer.put(Printed::Byte(self.parallel));
        }
        self.disc_control = v;
    }
    /// T states in a serial bit, from where the ROM keeps it.
    fn baud(&self, at: u16) -> u32 {
        (u16::from_le_bytes([self.peek(at), self.peek(at + 1)]) as u32 + 2) * 26
    }
    fn set_paging(&mut self, a: u8, b: u8) {
        if (a ^ self.port_7ffd) & 8 != 0 {
            self.draw();
        }
        (self.port_7ffd, self.port_1ffd) = (a, b);
        self.remap();
    }

    // MARK: Memory

    #[inline(always)]
    pub fn peek(&self, a: u16) -> u8 {
        self.mem[self.map[a as usize >> 13] + (a as usize & 0x1FFF)]
    }
    pub fn poke(&mut self, a: u16, v: u8) -> bool {
        let at = self.into[a as usize >> 13];
        if at == NOWHERE {
            return false;
        }
        self.draw();
        self.mem[at + (a as usize & 0x1FFF)] = v;
        true
    }
    pub fn word(&self, a: u16) -> u16 {
        u16::from_le_bytes([self.peek(a), self.peek(a.wrapping_add(1))])
    }
}

impl z80::Bus for Bus {
    #[inline(always)]
    fn fetch(&mut self, a: u16) -> u8 {
        if self.hooks {
            self.before_fetch(a);
        }
        self.hold(a);
        self.t += 4;
        let v = self.peek(a);
        if a == 0x0700 && self.over == Over::If1 {
            self.page(Over::None);
        }
        v
    }
    #[inline(always)]
    fn read(&mut self, a: u16) -> u8 {
        self.hold(a);
        self.t += 3;
        let v = self.peek(a);
        if let Some(w) = &mut self.watch {
            w.note(a as u32, v as u32, v as u32, false, false);
        }
        v
    }
    #[inline(always)]
    fn write(&mut self, a: u16, v: u8) {
        self.hold(a);
        self.t += 3;
        let at = self.into[a as usize >> 13] + (a as usize & 0x1FFF);
        if at.wrapping_sub(self.screen) < 0x1B00 {
            self.draw();
        }
        if self.watch.is_some() {
            let was = self.peek(a);
            self.watch.as_mut().unwrap().note(a as u32, v as u32, was as u32, true, false);
        }
        self.mem[at] = v;
    }
    fn input(&mut self, p: u16) -> u8 {
        self.port_early(p);
        self.port_late(p);
        let v = self.port_read(p);
        self.t += 1;
        if let Some(w) = &mut self.watch {
            w.note(p as u32, v as u32, v as u32, false, true);
        }
        v
    }
    fn output(&mut self, p: u16, v: u8) {
        self.port_early(p);
        self.port_write(p, v);
        self.port_late(p);
        self.t += 1;
        if let Some(w) = &mut self.watch {
            w.note(p as u32, v as u32, v as u32, true, true);
        }
    }
    fn acknowledge(&mut self) -> u8 {
        self.t += 7;
        0xFF
    }
    #[inline(always)]
    fn idle(&mut self, a: u16, t: u32) {
        if self.contended[a as usize >> 14] && !self.video.time.gate_array {
            for _ in 0..t {
                self.t += self.delays[self.t as usize] as u32 + 1;
            }
        } else {
            self.t += t;
        }
    }
    #[inline(always)]
    fn take_nmi(&mut self) -> bool {
        self.nmi && std::mem::take(&mut self.nmi)
    }
    #[inline(always)]
    fn interrupting(&self) -> bool {
        self.t < self.video.time.interrupt
    }
}
impl Bus {
    fn port_early(&mut self, p: u16) {
        if !self.video.time.gate_array {
            self.hold(p);
        }
        self.t += 1;
    }
    fn port_late(&mut self, p: u16) {
        if self.video.time.gate_array {
            self.t += 2;
        } else if p & 1 == 0 {
            self.t += self.delays[self.t as usize] as u32 + 2;
        } else if self.contended[p as usize >> 14] {
            for _ in 0..2 {
                self.t += self.delays[self.t as usize] as u32 + 1;
            }
            self.t += self.delays[self.t as usize] as u32;
        } else {
            self.t += 2;
        }
    }
}

pub struct Spectrum {
    pub cpu: Z80,
    pub bus: Bus,
    /// Where each of its ROMs starts a statement, and reports an error.
    statements: [u16; 4],
    reports: [u16; 4],
}

const MAGIC: &[u8] = b"ZXSP\x01";

impl Spectrum {
    pub fn new(model: Model, roms: &Roms) -> Result<Box<dyn Computer>, String> {
        let (name, size) = match model {
            Model::Spectrum128 => ("128.rom", 0x8000),
            Model::Plus2 => ("plus2.rom", 0x8000),
            Model::Plus2A => ("plus2a.rom", 0x10000),
            Model::Plus3 => ("plus3.rom", 0x10000),
            _ => ("48.rom", 0x4000),
        };
        let mut built_in = vec![(ROM, roms.load(name, size)?)];
        if size < 0x10000 {
            built_in.extend([(IF1_ROM, roms.load("if1.rom", 0x2000)?), (1, roms.load("plusd.rom", 0x2000)?), (2, roms.load("disciple.rom", 0x2000)?)]);
        }
        let video = Video::new(model);
        let bus = Bus {
            model, base: 0, t: 0, mem: vec![0; SIZE], map: [0; 8], into: [0; 8], contended: [false; 4], delays: video.time.delays(), screen: 0, video, port_7ffd: 0, port_1ffd: 0,
            // (The +2's joystick sockets are Sinclair's; so are the +3's.)
            fitted: Fitted { joysticks: if matches!(model, Model::Plus2 | Model::Plus2A | Model::Plus3) { [2, 3] } else { [1, 3] }, ..Fitted::default() },
            own: OwnRoms::default(), built_in, over: Over::None, swapped: false, hooks: false, nmi: false, pressed: false, psg: Psg::default(), ay_out: (0.0, 0.0), dac: 128, ula: 7, sound: Sound::default(), sound_at: 0, ay_phase: 0,
            tape: Deck::always_on(size == 0x4000), looked: false, last_look: 0, last_b: 0, looks: 0, started: false, fdc: Fdc::default(), wd: Wd::default(), disc_control: 0, if1: If1::default(), zx: ZxPrinter::default(),
            serial: if1::Serial::default(), parallel: 0, printer: Printer::default(), input: [0; INPUT], typist: Typist::quick(), patience: 0, keys: [0; 8], watch: None,
            settings: Settings { tape_sound: true, fast_load: true, fast_disc: false, autoplay: true },
        };
        let mut s = Spectrum { cpu: Z80::default(), bus, statements: [0; 4], reports: [0; 4] };
        s.rom_changed();
        s.power_cycle();
        Ok(Box::new(s))
    }

    /// Looks for the places the debugger needs, as they're not the same in each ROM.
    fn rom_changed(&mut self) {
        self.bus.load_roms();
        for p in 0..4 {
            let r = &self.bus.mem[ROM + p * 0x4000..][..0x4000];
            let find = |f: &dyn Fn(&[u8]) -> bool, n: usize| r.windows(n).position(f).map_or(0, |a| a as u16);
            // CP ":" ; JR Z ; LD HL ; PUSH HL ; LD C,A ; RST $20: a statement's about to be looked up.
            let s = find(&|w| w[0] == 0xFE && w[1] == 0x3A && w[2] == 0x28 && w[4] == 0x21 && w[7..] == [0xE5, 0x4F, 0xE7], 10);
            self.statements[p] = if s > 0 { s + 4 } else { 0 };
            // HALT ; RES 5,(IY+1): something's stopped the program.
            self.reports[p] = find(&|w| w == [0x76, 0xFD, 0xCB, 0x01, 0xAE], 5);
        }
        self.bus.remap();
    }

    #[inline(always)]
    fn one(&mut self) {
        if self.cpu.pc == 0x056C || self.cpu.pc == 0x04D0 {
            self.tape_trap();
        }
        if self.bus.if1.hold {
            if self.held() {
                return;
            }
        }
        self.cpu.step(&mut self.bus);
        if self.bus.looked {
            self.bus.listen(self.cpu.r[z80::B]);
        }
        if self.bus.t >= self.bus.video.time.frame {
            self.bus.end_frame();
        }
    }
    /// Interface 1 holds the CPU at its next look at the network until a byte starts.
    #[inline(never)]
    fn held(&mut self) -> bool {
        let b = &mut self.bus;
        if b.peek(self.cpu.pc) != 0xDB || b.peek(self.cpu.pc.wrapping_add(1)) != 0xF7 {
            return false;
        }
        // A byte starts with the wire going quiet for 40 T states, and then come its bits. The screen can hold the
        // sender up by 24 or so, never the other way, so look late in them.
        if b.if1.fell > 0 && b.now() >= b.if1.fell + 61 || b.now() > b.if1.hold_until {
            b.if1.hold = false;
            return false;
        }
        b.t += 1;
        if b.t >= b.video.time.frame {
            b.end_frame();
        }
        true
    }

    /// The ROM's about to load or save a block: do it at once, if that's wanted.
    #[inline(never)]
    fn tape_trap(&mut self) {
        let b = &mut self.bus;
        if !b.settings.fast_load || !b.in_basic_rom() {
            return;
        }
        let now = b.now();
        let c = &mut self.cpu;
        if c.pc == 0x04D0 {
            if !b.tape.recording {
                return;
            }
            let n = c.de();
            let mut d = vec![c.r[z80::A]];
            d.extend((0..n).map(|i| b.peek(c.ix.wrapping_add(i))));
            d.push(d.iter().fold(0, |a, b| a ^ b));
            b.tape.record_block(now, &d);
            c.ix = c.ix.wrapping_add(n);
            c.set_pair(z80::D, 0);
            c.r[z80::F] |= z80::CF;
        } else {
            b.tape.run(now);
            if b.tape.recording {
                return;
            }
            let Some(i) = b.tape.next_rom_block() else { return };
            let tape = b.tape.tape.clone().unwrap();
            let d = &tape.blocks[i].data;
            b.tape.skip_block(i);
            (b.tape.playing, b.started) = (false, false);
            b.last_look = now;
            b.draw();
            let (want, load) = (c.alt[z80::A], c.alt[z80::F] & z80::CF != 0);
            let mut good = d[0] == want;
            let mut parity = d[0];
            if good {
                let n = c.de();
                let mut done = 0;
                for i in 0..n {
                    let Some(v) = d.get(1 + i as usize) else { good = false; break };
                    let at = c.ix.wrapping_add(i);
                    parity ^= v;
                    if load {
                        b.poke(at, *v);
                    } else if b.peek(at) != *v {
                        good = false;
                        break;
                    }
                    c.r[z80::L] = *v;
                    done = i + 1;
                }
                c.ix = c.ix.wrapping_add(done);
                c.set_pair(z80::D, n - done);
                if good {
                    parity ^= d.get(1 + n as usize).copied().unwrap_or(!parity);
                    good = parity == 0;
                }
            }
            (c.r[z80::A], c.r[z80::H]) = (parity, parity);
            c.r[z80::F] = if good { z80::ZF | z80::CF } else { 0 };
            c.r[z80::B] = 0xB0;
        }
        c.pc = b.word(c.sp);
        c.sp = c.sp.wrapping_add(2);
    }

    fn sync(&mut self, s: &mut State) {
        self.cpu.sync(s);
        let b = &mut self.bus;
        b.base.sync(s);
        b.t.sync(s);
        s.bytes(&mut b.mem[..KEPT]);
        b.fitted.sync(s);
        b.port_7ffd.sync(s);
        b.port_1ffd.sync(s);
        b.over.sync(s);
        b.swapped.sync(s);
        b.nmi.sync(s);
        b.pressed.sync(s);
        b.video.sync(s);
        b.psg.sync(s);
        b.dac.sync(s);
        b.ula.sync(s);
        b.sound_at.sync(s);
        b.ay_phase.sync(s);
        b.tape.sync(s);
        b.last_look.sync(s);
        b.last_b.sync(s);
        b.looks.sync(s);
        b.started.sync(s);
        b.fdc.sync(s);
        b.wd.sync(s);
        b.disc_control.sync(s);
        b.if1.sync(s);
        b.zx.sync(s);
        b.serial.sync(s);
        b.parallel.sync(s);
        b.input.sync(s);
        b.typist.sync(s);
        b.patience.sync(s);
    }
    fn restore(&mut self, d: &[u8]) -> bool {
        let fitted = self.bus.fitted.clone();
        let mut s = State::loader(d);
        self.sync(&mut s);
        let b = &mut self.bus;
        let ok = s.complete() && b.t < b.video.time.frame + 512 && b.ay_phase < 16;
        if !ok {
            (b.t, b.ay_phase) = (0, 0);
        }
        b.sound_at = b.sound_at.min(b.now());
        if b.fitted != fitted {
            b.load_roms();
        }
        b.remap();
        b.press();
        b.looked = false;
        b.video.picture.ready = false;
        ok
    }

    pub fn is_menu(&self) -> bool {
        self.bus.is_128() && self.bus.mem[7 * 0x4000 + 0x2C0D] & 2 != 0 && self.bus.peek(0x5C3B) & 0x10 != 0 && self.cpu.iy == 0x5C3A
    }
    /// Characters as keys, for whatever's listening: words are one key at a 48K's prompt.
    fn type_now(&mut self, t: &str) {
        let keywords = self.bus.peek(0x5C71) & 0x20 == 0 && self.cpu.im == 1 && self.cpu.iy == 0x5C3A && self.basic_line().is_none() && !(self.bus.is_128() && self.bus.peek(0x5C3B) & 0x10 != 0);
        self.bus.patience = 250;
        for (i, part) in t.split('\u{1}').enumerate() {
            if i > 0 {
                self.bus.typist.pause(25);
            }
            for k in zxbasic::strokes(part, keywords) {
                self.bus.typist.press(&k);
            }
        }
    }
}
