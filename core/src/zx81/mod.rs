//! The ZX80, the ZX81 and the Timex Sinclair 1000, and what plugs into them.

mod basic;
mod bus;
mod inspect;
mod printer;
mod tapes;
mod typing;

pub use inspect::look;
pub use tapes::on_tape;

use crate::computer::*;
use crate::media::extension;
use crate::state::{State, Sync};
use crate::tape::{Deck, Tape};
use crate::z80::Z80;
use basic::Basic;
use bus::{Bus, Fitted, HZ};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use tapes::Program;

type Rom = Arc<Vec<u8>>;

// What the machine does when the ROM gets somewhere.
const LOAD: u8 = 1;
const SAVE: u8 = 2;
const DONE: u8 = 3;
const WAIT: u8 = 4;
const KEY: u8 = 5;
const STATEMENT: u8 = 6;
const ENDED: u8 = 7;

pub struct Zx81 {
    model: Model,
    cpu: Z80,
    bus: Bus,
    /// The 4K and 8K ROMs these places are known in, and the first edition of the 8K one.
    known: [Rom; 2],
    first: Option<Rom>,
    /// Which is fitted, or a file.
    rom: String,
    rom_file: String,
    hooks: Box<[u8; 0x2000]>,
    fast_load: bool,
    /// BASIC's running a program.
    running: bool,
    /// Where the stack was at the program's first statement, for the ZX80, which doesn't keep note.
    stack: u16,
}

const MAGIC: &[u8] = b"ZX81\x01";

impl Zx81 {
    pub fn new(model: Model, roms: &Roms) -> Result<Box<dyn Computer>, String> {
        let known = [roms.load("zx80.rom", 0x1000)?, roms.load("zx81.rom", 0x2000)?];
        let first = roms.load("zx81-550.rom", 0x2000).ok();
        let zx80 = model == Model::Zx80;
        let ram = match model {
            Model::Zx80 => 1,
            Model::Ts1000 => 2,
            _ => 16,
        };
        let fitted = Fitted { ram, wrx: true, characters: 0, printer: !zx80, zonx: false, joystick: true };
        let rom = &known[!zx80 as usize];
        let basic = Arc::new(Basic::new(rom, rom));
        let mut c = Zx81 {
            model, cpu: Z80::default(), bus: Bus::new(fitted, zx80, model == Model::Ts1000, basic), first, rom: if zx80 { "zx80" } else { "zx81" }.into(), rom_file: String::new(),
            hooks: Box::new([0; 0x2000]), known, fast_load: true, running: false, stack: 0,
        };
        let rom = c.known[!zx80 as usize].clone();
        c.fit_rom(&rom);
        c.power_cycle();
        Ok(Box::new(c))
    }

    fn fit_rom(&mut self, rom: &[u8]) {
        self.bus.set_rom(rom);
        self.learn();
    }
    /// Finds its way round the ROM that's fitted.
    fn learn(&mut self) {
        let rom = self.bus.rom();
        let b = Basic::new(rom, &self.known[(rom.len() == 0x2000) as usize]);
        self.hooks.fill(0);
        let at = &b.at;
        for (a, k) in [(at.loaded, DONE), (at.done, DONE), (at.load, LOAD), (at.save, SAVE), (at.wait[0], WAIT), (at.wait[1], WAIT), (at.key[0], KEY), (at.key[1], KEY), (at.statement, STATEMENT), (at.ended, ENDED)] {
            if a > 0 {
                self.hooks[a as usize] = k;
            }
        }
        self.bus.basic = Arc::new(b);
    }

    #[inline(always)]
    fn one(&mut self) {
        let pc = self.cpu.pc as usize;
        if pc < 0x2000 && self.hooks[pc] != 0 {
            self.hook(self.hooks[pc]);
        }
        self.bus.halted = self.cpu.halted;
        self.cpu.step(&mut self.bus);
    }

    #[inline(never)]
    fn hook(&mut self, k: u8) {
        match k {
            WAIT => self.bus.waiting = true,
            KEY if self.bus.waiting => {
                self.bus.waiting = false;
                self.bus.taken += 1;
            }
            // (Commands typed without a line number have one that's too big.)
            STATEMENT => {
                let running = self.line() < 0x4000;
                if running && !self.running {
                    self.stack = self.cpu.sp;
                }
                self.running = running;
            }
            ENDED => self.running = false,
            SAVE => self.bus.begin_saving(),
            DONE if self.bus.saving => {
                self.bus.saving = false;
                self.bus.motor();
            }
            LOAD => self.load(),
            _ => {}
        }
    }

    /// The ROM's about to listen for a program: hands it one, or presses PLAY.
    fn load(&mut self) {
        let Some(tape) = self.bus.deck.tape.clone() else { return };
        let zx80 = self.bus.basic.zx80;
        if self.fast_load {
            // Its name's at DE, unless any will do.
            let mut name = vec![];
            if !zx80 && self.cpu.de() & 0x8000 == 0 {
                for i in 0..128 {
                    let c = self.bus.peek(self.cpu.de().wrapping_add(i));
                    name.push(c & 0x7F);
                    if c & 0x80 != 0 {
                        break;
                    }
                }
            }
            let mut l = tapes::programs(&tape, zx80);
            l.retain(|f| name.is_empty() || f.program.name == name);
            // The next, or if they've all gone by, the first.
            let at = self.bus.deck.at;
            if let Some(f) = l.iter().find(|f| f.from + 50_000 >= at).or(l.first()) {
                let top = 0x4000 + self.bus.fitted.ram as usize * 1024;
                let from = f.program.start();
                let end = self.end_of(&f.program);
                for (i, b) in f.program.data.iter().enumerate().take(end.min(top) - from as usize) {
                    self.bus.poke(from + i as u16, *b);
                }
                self.bus.deck.seek(f.to);
                self.cpu.pc = self.bus.basic.at.loaded;
                return;
            }
        }
        if self.bus.deck.at >= tape.length {
            self.bus.deck.seek(0);
        }
        self.bus.deck.playing = true;
    }
    /// Where a program says it ends.
    fn end_of(&self, p: &Program) -> usize {
        let at = if p.zx80 { 0xA } else { 0xB };
        (u16::from_le_bytes([p.data[at], p.data[at + 1]]) as usize).clamp(p.start() as usize, 0xFFFF)
    }

    /// The line BASIC's on, whether or not it's running.
    fn line(&self) -> u16 {
        self.bus.word(if self.bus.basic.zx80 { 0x4002 } else { 0x4007 })
    }

    /// Off and on, and through to wanting a key.
    fn boot(&mut self) -> Result<(), String> {
        self.power_cycle();
        self.until_ready(15)
    }
    fn until_ready(&mut self, seconds: u64) -> Result<(), String> {
        let end = self.bus.now + HZ * seconds;
        while !self.bus.waiting && self.bus.now < end {
            self.one();
        }
        self.bus.sound_to(self.bus.now);
        self.bus.sound.output.clear();
        self.bus.picture.ready = false;
        if self.bus.waiting { Ok(()) } else { Err("BASIC isn’t ready for that.".into()) }
    }

    /// Makes these the program, and starts BASIC off with it.
    fn set_lines(&mut self, lines: &BTreeMap<u16, Vec<u8>>) -> Result<(), String> {
        // (Wherever the display is in what's about to change, it isn't going back there.)
        self.until_ready(1)?;
        let b = &mut self.bus;
        let zx80 = b.basic.zx80;
        let program = b.basic.build(lines);
        let start = b.basic.program();
        let end = start as usize + program.len();
        // (For the display, and a little to work in.)
        let room = if !zx80 && b.peek(0x4005) >= 0x4D { 1000 } else { 200 };
        let top = if zx80 { b.top() } else { b.word(0x4004) };
        if end + room > top as usize {
            return Err(format!("That program’s too big: it’s {} bytes, and there’s room for {}.", program.len(), (top - start) as usize - room));
        }
        for (i, v) in program.iter().enumerate() {
            b.poke(start + i as u16, *v);
        }
        let end = end as u16;
        let first = lines.keys().next().copied().unwrap_or(0);
        if zx80 {
            b.poke(end, 0x80);
            for (a, v) in [(0x4008, end), (0x400A, end + 1), (0x4006, first), (0x4013, 0), (0x4015, 0)] {
                b.poke_word(a, v);
            }
            b.poke(0x4000, 0xFF);
            // Not in the middle of INPUT.
            b.poke(0x4019, b.peek(0x4019) & !0x20);
            self.cpu.sp = top - 2;
        } else {
            // The ROM keeps the display's lines whole if there's memory for it, and is slow to fill out short ones.
            let across = if b.peek(0x4005) >= 0x4D { 33 } else { 1 };
            let vars = end + 1 + 24 * across;
            for i in end..vars {
                b.poke(i, if (i - end) % across == 0 { 0x76 } else { 0 });
            }
            b.poke(vars, 0x80);
            for (a, v) in [(0x400C, end), (0x400E, end + 1), (0x4010, vars), (0x4014, vars + 1), (0x401A, vars + 1), (0x401C, vars + 1), (0x4029, end), (0x400A, first), (0x4023, 0), (0x4018, 0), (0x4002, top - 4)] {
                b.poke_word(a, v);
            }
            b.poke(0x4000, 0xFF);
            b.poke(0x402D, 0);
            // SLOW, if it was, is started again.
            b.poke(0x403B, b.peek(0x403B) & !0x81);
            b.nmi_on = false;
            self.cpu.sp = top - 2;
        }
        b.waiting = false;
        self.running = false;
        (self.cpu.halted, self.cpu.iff1, self.cpu.iff2, self.cpu.iy) = (false, false, false, 0x4000);
        self.cpu.pc = b.basic.at.restart;
        Ok(())
    }

    fn sync(&mut self, s: &mut State) {
        self.cpu.sync(s);
        self.bus.sync(s);
        self.running.sync(s);
        self.stack.sync(s);
    }
    fn restore(&mut self, d: &[u8]) -> bool {
        let mut s = State::loader(d);
        let rom = self.bus.rom().to_vec();
        self.sync(&mut s);
        if self.bus.rom() != rom {
            self.learn();
            self.rom_file.clear();
            let is = |k: &Rom| **k == self.bus.rom();
            if is(&self.known[0]) {
                self.rom = "zx80".into();
            } else if is(&self.known[1]) {
                self.rom = "zx81".into();
            } else if self.first.as_ref().is_some_and(is) {
                self.rom = "zx81-550".into();
            } else {
                self.rom_file = "Another ROM".into();
            }
        }
        self.bus.compose();
        s.complete()
    }

    /// Memory for a program, and for BASIC to work in.
    fn make_room(&mut self, p: &Program) -> Option<u8> {
        let end = self.end_of(p).max(p.start() as usize + p.data.len()) - 0x4000 + 250;
        let had = self.bus.fitted.ram;
        if end <= had as usize * 1024 {
            return None;
        }
        self.bus.fitted.ram = [16, 32, 48].into_iter().find(|k| end <= *k as usize * 1024).unwrap_or(48);
        self.bus.remap();
        Some(self.bus.fitted.ram)
    }
    /// What SAVE would put on a tape.
    fn program_now(&self) -> Result<Vec<u8>, String> {
        let zx80 = self.bus.basic.zx80;
        let (from, end) = if zx80 { (0x4000, self.bus.word(0x400A)) } else { (0x4009, self.bus.word(0x4014)) };
        if end <= from + 0x28 || end as u32 > 0x4000 + self.bus.fitted.ram.min(48) as u32 * 1024 {
            return Err("There’s no program to save: BASIC isn’t running.".into());
        }
        let mut data: Vec<u8> = (from..end).map(|a| self.bus.peek(a)).collect();
        if !zx80 {
            // SAVE's always done in FAST, and SLOW comes back after.
            data[0x403B - 0x4009] &= 0x7F;
        }
        Ok(data)
    }
}

impl Computer for Zx81 {
    fn model(&self) -> Model {
        self.model
    }

    // MARK: Time

    fn hz(&self) -> u64 {
        HZ
    }
    fn now(&self) -> u64 {
        self.bus.now
    }
    fn frame_cycles(&self) -> u64 {
        self.scanlines() as u64 * bus::LINE
    }
    fn step(&mut self) {
        self.one();
    }
    fn run(&mut self, target: u64, frame: bool) -> Stop {
        let mut stop = Stop::Done;
        while self.bus.now < target {
            self.one();
            if self.bus.picture.ready {
                self.bus.picture.ready = false;
                if frame {
                    stop = Stop::Frame;
                    break;
                }
            }
        }
        self.bus.sound_to(self.bus.now);
        stop
    }
    fn power_cycle(&mut self) {
        self.bus.forget();
        self.reset();
    }
    fn reset(&mut self) {
        self.bus.reset();
        self.cpu.reset();
        self.running = false;
    }
    fn boot_seconds(&self) -> f64 {
        // It tries every byte of memory first, as far as 32K, however little there is.
        if self.bus.basic.zx80 { 1.0 } else { 2.5 }
    }
    fn is_loading(&self) -> bool {
        self.bus.deck.running() || self.bus.saving || self.bus.typist.busy()
    }

    // MARK: What it shows, and hears

    fn picture(&self) -> &Picture {
        &self.bus.picture
    }
    fn picture_mut(&mut self) -> &mut Picture {
        &mut self.bus.picture
    }
    fn compose(&mut self) {
        self.bus.compose();
    }
    fn scanline(&self) -> u32 {
        self.bus.line
    }
    fn scanlines(&self) -> u32 {
        if self.bus.sixty { 262 } else { 310 }
    }
    fn sound(&mut self) -> &mut Sound {
        &mut self.bus.sound
    }
    fn input(&self) -> Input {
        self.bus.input
    }
    fn set_input(&mut self, i: Input) {
        self.bus.input = i;
    }
    fn type_text(&mut self, t: &str) {
        self.bus.typist.add(t);
    }
    fn is_typing(&self) -> bool {
        self.bus.typist.busy()
    }
    fn stop_typing(&mut self) {
        self.bus.typist = Default::default();
    }
    fn screen_text(&self) -> Vec<String> {
        let (b, mut a) = (&self.bus, self.bus.word(0x400C));
        if !(0x4000..0xFF00).contains(&a) {
            return vec![];
        }
        // (It starts with the end of a line.)
        a += (b.peek(a) == 0x76) as u16;
        (0..24).map(|_| {
            let mut l = String::new();
            while b.peek(a) != 0x76 && l.chars().count() < 32 {
                l.push(b.basic.character(b.peek(a)));
                a = a.wrapping_add(1);
            }
            a = a.wrapping_add((b.peek(a) == 0x76) as u16);
            l.trim_end().to_string()
        }).collect()
    }
    fn printer(&mut self) -> &mut Printer {
        &mut self.bus.printed
    }
    fn lights(&mut self) -> u32 {
        let b = &self.bus;
        b.deck.running() as u32 | (b.deck.recording as u32) << 1 | (b.typist.busy() as u32) << 5 | ((b.listening && b.deck.running()) as u32) << 7
    }

    // MARK: The CPU

    fn pc(&self) -> u32 {
        self.cpu.pc as u32
    }
    fn sp(&self) -> u32 {
        self.cpu.sp as u32
    }
    fn interrupts(&self) -> u64 {
        self.cpu.interrupts
    }
    fn register(&self, name: &str) -> Option<u32> {
        inspect::register(self, name)
    }
    fn set_register(&mut self, name: &str, value: u32) -> bool {
        inspect::set_register(&mut self.cpu, name, value)
    }
    fn registers(&self) -> Value {
        inspect::registers(&self.cpu)
    }
    fn trace_line(&self) -> String {
        let c = &self.cpu;
        format!("AF={:04X} BC={:04X} DE={:04X} HL={:04X} IX={:04X} IY={:04X} SP={:04X}", c.af(), c.bc(), c.de(), c.hl(), c.ix, c.iy, c.sp)
    }
    fn instruction(&self, at: u32, name: &dyn Fn(u32) -> Option<String>) -> crate::disasm::Instruction {
        crate::disasm::disassemble(at as u16, &|a| self.bus.peek(a), name)
    }
    fn call_stack(&self) -> Vec<CallFrame> {
        inspect::call_stack(self)
    }

    // MARK: Memory

    fn address_space(&self) -> u32 {
        0x10000
    }
    fn peek(&self, a: u32) -> u8 {
        if a < 0x10000 { self.bus.peek(a as u16) } else { 0xFF }
    }
    fn poke(&mut self, a: u32, v: u8) -> bool {
        let ok = a < 0x10000 && !self.is_rom(a);
        if ok {
            self.bus.poke(a as u16, v);
        }
        ok
    }
    fn regions(&self) -> Vec<Region> {
        let f = &self.bus.fitted;
        let mut out = vec![Region { name: "ROM".into(), start: 0, length: self.bus.rom_size as u32, writable: false }];
        let mut add = |n: &str, start: u32, length: u32| out.push(Region { name: n.into(), start, length, writable: true });
        if f.ram == 64 || f.characters == 1 {
            add("RAM at 8K", 0x2000, 0x2000);
        }
        add("RAM", 0x4000, f.ram.min(48) as u32 * 1024);
        if f.characters == 2 {
            add("Characters", 0x8400, 0x400);
        }
        out
    }
    fn place(&self, a: u32) -> String {
        let a = a as u16;
        if self.bus.is_rom(a) {
            return if a as usize >= self.bus.rom_size { "ROM, again" } else { "ROM" }.into();
        }
        if self.bus.is_qs(a) {
            return "Characters".into();
        }
        let end = 0x4000 + self.bus.fitted.ram.min(48) as u32 * 1024;
        if a as u32 >= end { "RAM, again" } else { "RAM" }.into()
    }
    fn is_rom(&self, a: u32) -> bool {
        self.bus.is_rom(a as u16)
    }
    fn watch(&mut self) -> &mut Option<Box<Watch>> {
        &mut self.bus.watch
    }
    fn port_name(&self, port: u32) -> String {
        inspect::port_name(self, port as u16)
    }
    fn system_symbols(&self) -> Vec<(u32, String)> {
        self.bus.basic.symbols()
    }

    // MARK: Hardware

    fn hardware(&self) -> Value {
        inspect::hardware(self)
    }
    fn configuration(&self) -> Value {
        let f = &self.bus.fitted;
        json!({
            "ram": f.ram.to_string(), "rom": self.rom, "romFile": self.rom_file, "characters": CHARACTERS[f.characters as usize].0, "wrx": f.wrx, "printer": f.printer, "zonx": f.zonx, "joystick": f.joystick,
        })
    }
    fn options(&self) -> Value {
        let c = self.configuration();
        let list = |l: &[(&str, &str)]| l.iter().map(|(i, n)| json!({"id": i, "name": n})).collect::<Vec<_>>();
        let mut roms = vec![("zx81", "ZX81, third edition"), ("zx81-550", "ZX81, first edition")];
        if self.first.is_none() {
            roms.pop();
        }
        if self.model == Model::Zx80 {
            roms.insert(0, ("zx80", "ZX80"));
        }
        json!([
            {"id": "ram", "name": "Memory", "about": "Above 16K, POKE RAMTOP or use machine code: BASIC only looks as far as 32768.", "kind": "choice", "value": c["ram"],
                "choices": list(&[("1", "1K"), ("2", "2K"), ("16", "16K RAM pack"), ("32", "32K"), ("48", "48K"), ("64", "64K")])},
            {"id": "rom", "name": "BASIC", "about": if self.model == Model::Zx80 { "The 8K ROM made a ZX80 nearly a ZX81, but for SLOW." } else { "The first edition had bugs in its arithmetic." }, "kind": "choice", "value": c["rom"], "choices": list(&roms)},
            {"id": "characters", "name": "Characters", "about": "Boards for making your own.", "kind": "choice", "value": c["characters"], "choices": list(&CHARACTERS)},
            {"id": "wrx", "name": "High resolution from RAM", "about": "Lets the picture’s patterns come from RAM, for programs with 256 by 192 dots: the WRX change.", "kind": "switch", "value": c["wrx"]},
            {"id": "printer", "name": "ZX Printer", "about": "Prints 32 characters across on silver paper. LPRINT, LLIST and COPY use it.", "kind": "switch", "value": c["printer"]},
            {"id": "zonx", "name": "ZON X-81", "about": "Bi-Pak’s three-channel sound, on ports $DF and $0F.", "kind": "switch", "value": c["zonx"]},
            {"id": "joystick", "name": "Joystick", "about": "An interface that presses the cursor keys, with 0 to fire.", "kind": "switch", "value": c["joystick"]},
            {"id": "romFile", "name": "Another ROM", "about": "A 4K or 8K ROM, instead of Sinclair’s.", "kind": "rom", "value": c["romFile"]},
        ])
    }
    fn configure(&mut self, a: &Value) -> Result<bool, String> {
        let mut f = self.bus.fitted;
        let text = |k: &str| match &a[k] {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            v => Some(v.to_string()),
        };
        if let Some(r) = text("ram") {
            let n = r.trim_end_matches(['K', 'k']).parse().ok().filter(|n| [1, 2, 16, 32, 48, 64].contains(n));
            f.ram = n.ok_or(format!("There’s no {r}K of memory for these: 1, 2, 16, 32, 48 or 64."))?;
        }
        if let Some(c) = text("characters") {
            f.characters = CHARACTERS.iter().position(|x| x.0 == c).ok_or(format!("“{c}” isn’t a character board: none, chr128 or qs."))? as u8;
        }
        for (k, v) in [("wrx", &mut f.wrx), ("printer", &mut f.printer), ("zonx", &mut f.zonx), ("joystick", &mut f.joystick)] {
            if let Some(on) = a[k].as_bool() {
                *v = on;
            }
        }
        // A ROM by its name, or anything else is a file.
        let (mut rom, mut file) = (self.rom.clone(), self.rom_file.clone());
        if let Some(r) = text("rom") {
            if matches!(r.as_str(), "zx81" | "zx81-550" | "zx80") {
                (rom, file) = (r, String::new());
            } else {
                file = r;
            }
        }
        if let Some(r) = text("romFile") {
            file = r;
        }
        let mut data = None;
        if (&rom, &file) != (&self.rom, &self.rom_file) {
            data = Some(if file.is_empty() {
                match rom.as_str() {
                    "zx80" if self.model != Model::Zx80 => return Err("Only a ZX80 can have the ZX80’s ROM.".into()),
                    "zx80" => self.known[0].clone(),
                    "zx81" => self.known[1].clone(),
                    _ => self.first.clone().ok_or("The first edition’s ROM isn’t here.")?,
                }
            } else {
                let d = std::fs::read(&file).map_err(|e| format!("The ROM can’t be read: {e}"))?;
                if d.len() != 0x2000 && d.len() != 0x1000 {
                    return Err(format!("A ROM for these is 4K or 8K, and that’s {} bytes.", d.len()));
                }
                Arc::new(d)
            });
        }
        let was = self.bus.fitted;
        self.bus.sound_to(self.bus.now);
        self.bus.fitted = f;
        let mapped = f.ram != was.ram || f.characters != was.characters;
        if let Some(d) = &data {
            (self.rom, self.rom_file) = (rom, file);
            self.fit_rom(d);
        } else {
            self.bus.remap();
        }
        if data.is_some() || mapped {
            self.power_cycle();
        }
        Ok(data.is_some() || mapped)
    }
    fn settings(&mut self, a: &Value) -> Value {
        let b = &mut self.bus;
        for (k, v) in [("tapeSound", &mut b.tape_sound), ("fastLoad", &mut self.fast_load)] {
            if let Some(on) = a[k].as_bool() {
                *v = on;
            }
        }
        // (The ZON X-81 has one loudspeaker, so there's no stereo to choose.)
        if let Some(l) = a["mutedChannels"].as_array() {
            b.psg.muted = l.iter().filter_map(|n| n.as_u64()).filter(|n| *n < 8).fold(0, |m, n| m | 1 << n);
        } else if let Some(m) = a["mutedChannels"].as_u64() {
            b.psg.muted = m as u8;
        }
        json!({"tapeSound": b.tape_sound, "fastLoad": self.fast_load, "mutedChannels": b.psg.muted})
    }

    // MARK: BASIC

    fn basic_line(&self) -> Option<u32> {
        let l = self.line();
        (self.running && l < 0x4000).then_some(l as u32)
    }
    #[inline]
    fn statement(&self) -> Option<Statement> {
        let at = self.bus.basic.at.statement;
        if self.cpu.pc != at || at == 0 || self.line() >= 0x4000 {
            return None;
        }
        Some(Statement { line: self.line() as u32, number: 1 })
    }
    fn basic_error(&self) -> Option<String> {
        // (A program's lines are checked as they're typed, too, with this flag off.)
        let at = self.bus.basic.at.error;
        if self.cpu.pc != at || at == 0 || !self.running || self.bus.peek(0x4001) & 0x80 == 0 {
            return None;
        }
        let code = if self.bus.basic.zx80 { self.bus.peek(0x4000) } else { self.cpu.hl() as u8 };
        let sign = char::from_digit(code as u32 + 1, 16).unwrap_or('?').to_ascii_uppercase();
        self.bus.basic.error(code).map(|t| format!("{t} ({sign})"))
    }
    fn basic_depth(&self) -> u32 {
        if !self.running {
            return 0;
        }
        let (top, sp) = if self.bus.basic.zx80 { (self.stack, self.cpu.sp) } else { (self.bus.word(0x4004).wrapping_sub(4), self.bus.word(0x4002)) };
        // (The stack has other things on it between the ZX80's statements.)
        (top.saturating_sub(sp) / 2).min(1000) as u32
    }
    fn listing(&self) -> Vec<BasicLine> {
        self.bus.basic.listing(&self.bus)
    }
    fn set_listing(&mut self, text: &str) -> Result<usize, String> {
        let l = self.bus.basic.parse(text)?;
        self.set_lines(&l)?;
        Ok(l.len())
    }
    fn variables(&self) -> Vec<Variable> {
        self.bus.basic.variables(&self.bus)
    }
    fn run_command(&self) -> &'static str {
        "RUN"
    }

    // MARK: Things to put in it

    fn knows(&self, name: &str, data: &[u8]) -> Option<&'static str> {
        if Tape::is(data) {
            return Some("tape");
        }
        if let Some(p) = Program::read(name, data) {
            return (p.zx80 == self.bus.basic.zx80).then_some("tape");
        }
        match extension(name).as_str() {
            "bas" => Some("basic"),
            "bin" => Some("code"),
            _ => None,
        }
    }
    fn insert(&mut self, name: &str, data: &[u8], _drive: usize, start: bool, options: &Value) -> Answer {
        let kind = self.knows(name, data).ok_or("That isn’t for this computer.")?;
        match kind {
            "basic" => {
                let text = String::from_utf8_lossy(data);
                self.bus.basic.parse(&text)?;
                if start {
                    self.boot()?;
                }
                let n = self.set_listing(&text)?;
                if start {
                    self.type_text("\u{2}RUN\n");
                }
                return Ok(json!({"lines": n}));
            }
            "code" => {
                let at = options["address"].as_u64().unwrap_or(self.bus.basic.program() as u64 + if self.bus.basic.zx80 { 3 } else { 5 }) as u32;
                let entry = options["entry"].as_u64().unwrap_or(at as u64) as u32;
                if start {
                    self.start_code(&[(at, data)], entry);
                } else {
                    data.iter().enumerate().for_each(|(i, b)| self.bus.poke((at as usize + i) as u16, *b));
                }
                return Ok(json!({"address": at, "entry": entry, "bytes": data.len()}));
            }
            _ => {}
        }
        let program = Program::read(name, data);
        let tape = match &program {
            Some(p) => p.tape(name.into()),
            None => Tape::open(data, HZ)?,
        };
        let mut v = crate::session::tape(&tape, HZ);
        let found = if start || program.is_none() { tapes::programs(&tape, self.bus.basic.zx80).into_iter().next().map(|f| f.program) } else { program };
        if start {
            if let Some(k) = found.as_ref().and_then(|p| self.make_room(p)) {
                v["ram"] = json!(k);
            }
            self.boot()?;
        }
        let b = &mut self.bus;
        b.deck.run(b.now);
        b.deck.insert(Some(Arc::new(tape)));
        if start {
            let run = found.is_some_and(|p| !p.starts_itself());
            self.type_text(if self.bus.basic.zx80 { "\u{2}LOAD\n" } else { "\u{2}LOAD \"\"\n" });
            if run {
                self.type_text("\u{2}RUN\n");
            }
        }
        Ok(v)
    }
    fn start_code(&mut self, parts: &[(u32, &[u8])], entry: u32) {
        let low = parts.iter().map(|p| p.0).min().unwrap_or(0);
        let end = parts.iter().map(|p| p.0 + p.1.len() as u32).max().unwrap_or(0);
        let program = self.bus.basic.program() as u32;
        // A line's number and length, and REM.
        let text = program + if self.bus.basic.zx80 { 3 } else { 5 };
        let top = 0x4000 + self.bus.fitted.ram.min(48) as u32 * 1024;
        if end > top && end <= 0x10000 {
            self.bus.fitted.ram = if end > 0xC000 { 48 } else if end > 0x8000 { 32 } else { 16 };
            self.bus.remap();
        }
        if self.boot().is_err() {
            return;
        }
        let place = |c: &mut Zx81| {
            for (a, d) in parts {
                d.iter().enumerate().for_each(|(i, b)| c.bus.poke((*a as usize + i) as u16, *b));
            }
        };
        if low < text && end > 0x4000 {
            // It has the system's own variables in it: it knows best.
            place(self);
            (self.cpu.pc, self.cpu.halted) = (entry as u16, false);
            return;
        }
        // Where BASIC keeps its program, code goes in a REM; and a USR starts it.
        let names = |n: &str| (0xE0..=0xFFu8).find(|c| self.bus.basic.name(*c) == Some(n)).unwrap_or(0);
        let mut lines = BTreeMap::new();
        if low < text + 0x2000 && low < top - 0x400 {
            let mut rem = vec![names("REM")];
            rem.resize((end - text) as usize + 1, 0);
            lines.insert(1, rem);
        }
        let _ = if lines.is_empty() { Ok(()) } else { self.set_lines(&lines) };
        place(self);
        self.type_text(&if self.bus.basic.zx80 { format!("\u{2}RANDOMISE USR({entry})\n") } else { format!("\u{2}RAND USR {entry}\n") });
    }
    fn deck(&mut self) -> Option<&mut Deck> {
        Some(&mut self.bus.deck)
    }
    fn drive(&mut self, a: &Value) -> Answer {
        if a["do"].is_string() { Err(format!("There are no drives for a {}.", self.model.info().name)) } else { Ok(Value::Null) }
    }
    fn drive_writes(&self, _: usize) -> u64 {
        0
    }
    fn drive_image(&self, _: usize) -> Option<Vec<u8>> {
        None
    }
    fn save_snapshot(&mut self, extension: &str) -> Result<Vec<u8>, String> {
        let zx80 = self.bus.basic.zx80;
        let kinds: &[&str] = if zx80 { &["o", "80"] } else { &["p", "81", "p81"] };
        if !kinds.contains(&extension) {
            return Err(format!("This computer’s programs are kept as {} files.", kinds[0]));
        }
        // In the middle of a statement, things are half moved: it's as it'll be after this one.
        let before = self.running.then(|| self.save_state());
        if before.is_some() {
            let (end, at) = (self.bus.now + HZ * 5, self.bus.basic.at.between);
            let printed = std::mem::take(&mut self.bus.printed);
            while self.running && self.cpu.pc != at && self.bus.now < end {
                self.one();
            }
            self.bus.printed = printed;
        }
        let data = self.program_now();
        if let Some(s) = before {
            self.load_state(&s)?;
        }
        // (P81s have a name: the program's isn't kept anywhere.)
        let name = if extension == "p81" { vec![0x35, 0x37, 0x34, 0x2C] } else { vec![] };
        Ok(Program { name, data: data?, zx80 }.bytes())
    }

    // MARK: States

    fn save_state(&mut self) -> Vec<u8> {
        let mut s = State::saver();
        s.bytes(&mut MAGIC.to_vec());
        self.sync(&mut s);
        s.finish()
    }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> {
        let body = d.strip_prefix(MAGIC).ok_or("That state’s from another version of MacSpectrum.")?;
        // A damaged one shouldn't leave the machine half changed.
        let before = self.save_state();
        if !self.restore(body) {
            self.restore(&before[MAGIC.len()..]);
            return Err("That state’s damaged.".into());
        }
        Ok(())
    }
    fn parts(&self) -> Parts {
        // (The ROM's small enough to be in the state.)
        vec![self.bus.deck.tape.clone().map(|t| t as Arc<dyn std::any::Any + Send + std::marker::Sync>)]
    }
    fn set_parts(&mut self, p: &Parts) {
        self.bus.deck.tape = p.first().cloned().flatten().and_then(|t| t.downcast().ok());
    }
}

const CHARACTERS: [(&str, &str); 3] = [("none", "The ROM’s"), ("chr128", "CHR$128, with RAM at 8K"), ("qs", "QS programmable characters")];
