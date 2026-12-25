//! The Sinclair QL: a 68008 at 7.5 MHz, the ZX8301 and ZX8302, an 8049 for
//! the keyboard and sound, and Microdrives. It starts with Minerva, the free ROM.

mod basic;
mod bus;
mod disasm;
mod ipc;
mod mdv;
mod screen;
mod symbols;

pub use disasm::instruction as disassemble;

use crate::computer::*;
use crate::disasm::Instruction;
use crate::m68k::{self, Cpu};
use crate::media::extension;
use crate::state::{State, Sync};
use crate::tape::Deck;
use basic::Hooks;
use bus::*;
use mdv::{Cartridge, Files};
use serde_json::{json, Value};
use std::sync::Arc;

const ROM: usize = 0xC000;
const CARTRIDGE: usize = 0x4000;
/// QDOS counts from the start of 1961, which is this long before Unix does.
const EPOCH: i64 = 283_996_800;
const VERSION: u32 = 1;

const DISPLAYS: [(&str, &str); 3] = [("ask", "Ask, as it did"), ("monitor", "A monitor (F1)"), ("tv", "A television (F2)")];
const MEMORY: [(u32, &str); 4] = [(128, "128K, as it came"), (384, "384K"), (640, "640K"), (896, "896K")];

pub struct Ql {
    cpu: Cpu,
    bus: Bus,
    rom: Arc<Vec<u8>>,
    /// The one that comes with this.
    minerva: Arc<Vec<u8>>,
    cartridge: Option<Arc<Vec<u8>>>,
    hooks: Hooks,
    /// What's fitted.
    memory: u32,
    rom_path: String,
    cartridge_path: String,
    /// What to press at the start screen: 0 leaves it to whoever's there, 1 is F1 and 2 F2.
    display: u8,
    muted: bool,
    /// Seconds its clock's ahead of Greenwich.
    zone: i64,
}

impl Ql {
    pub fn new(_: Model, roms: &Roms) -> Result<Box<dyn Computer>, String> {
        let minerva = roms.load("minerva.rom", ROM)?;
        let mut q = Ql {
            cpu: Cpu::new(m68k::Model::M68000, false), bus: Bus::new(), rom: minerva.clone(), minerva, cartridge: None, hooks: Hooks::default(),
            memory: 128, rom_path: String::new(), cartridge_path: String::new(), display: 0, muted: false, zone: 0,
        };
        q.fit();
        q.power_cycle();
        Ok(Box::new(q))
    }

    /// Puts the ROMs where the processor sees them.
    fn fit(&mut self) {
        self.bus.mem[..RAM].fill(0);
        self.bus.mem[..self.rom.len()].copy_from_slice(&self.rom);
        if let Some(c) = &self.cartridge {
            self.bus.mem[ROM..ROM + c.len()].copy_from_slice(c);
        }
        self.hooks = Hooks::find(&self.rom);
    }

    fn one(&mut self) {
        self.cpu.step(&mut self.bus);
        if self.bus.now >= self.bus.next {
            self.bus.events();
        }
    }
    /// Runs until something's so, for so many seconds at most.
    fn until(&mut self, seconds: f64, what: impl Fn(&Ql) -> bool) -> bool {
        let end = self.bus.now + (seconds * HZ as f64) as u64;
        while self.bus.now < end {
            if what(self) {
                return true;
            }
            self.run(self.bus.now + FRAME / 2, false);
        }
        what(self)
    }
    /// Gets SuperBASIC to where a line can be typed.
    fn prompt(&mut self) -> Result<(), String> {
        if self.bus.at_prompt() {
            return Ok(());
        }
        self.bus.start_key = self.display.max(1);
        let ready = self.until(30.0, |q| q.bus.at_prompt());
        self.bus.start_key = 0;
        if ready { Ok(()) } else { Err("SuperBASIC isn’t waiting for a line. Break into what’s running, or restart the QL.".into()) }
    }

    fn typed(&mut self, t: &str) {
        for c in t.chars() {
            if c == '\u{1}' {
                self.bus.typist.pause(25);
            } else if let Some(k) = crate::keys::for_character(Family::Ql, c) {
                self.bus.typist.press(&k);
            }
        }
    }

    fn slot(&self, a: &Value) -> Result<usize, String> {
        let n = a["drive"].as_u64().unwrap_or(0) as usize;
        if n < 8 { Ok(n) } else { Err("There are eight Microdrives, numbered here from 0.".into()) }
    }
    fn described(&self, n: usize) -> Value {
        let Some(c) = &self.bus.mdv.drives[n].cartridge else { return Value::Null };
        let mut v = match Files::open(c.image()) {
            Ok(f) => f.describe(),
            Err(_) => json!({"format": "Unformatted", "title": "", "files": []}),
        };
        (v["protected"], v["writes"]) = (json!(c.protected), json!(c.writes));
        v
    }
    /// The clock, as QDOS dates files.
    fn seconds(&self) -> u32 {
        self.bus.io.seconds(self.bus.now)
    }

    /// SuperBASIC as text, with a number on each line for LOAD.
    fn numbered(text: &str) -> Vec<u8> {
        let lines: Vec<&str> = text.lines().map(|l| l.trim_end()).filter(|l| !l.trim().is_empty()).collect();
        let bare = !lines.iter().any(|l| l.trim_start().starts_with(|c: char| c.is_ascii_digit()));
        let mut out = vec![];
        for (i, l) in lines.iter().enumerate() {
            let l = if bare { format!("{} {}", 100 + 10 * i, l) } else { l.trim_start().to_string() };
            out.extend(l.chars().map(screen::byte));
            out.push(10);
        }
        out
    }

    /// A cartridge made of a ZIP's files.
    fn pack(name: &str, d: &[u8], seconds: u32) -> Result<Cartridge, String> {
        let title: String = name.rsplit_once('.').map_or(name, |n| n.0).chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect();
        let mut c = Cartridge::blank(&title, seconds as u16);
        let mut files = mdv::zipped(d)?;
        // (Whatever folder they're all in isn't part of their names.)
        while let Some(p) = files.first().and_then(|f| f.0.split_once('_')).map(|p| format!("{}_", p.0)).filter(|p| files.len() > 1 && !files.iter().any(|f| f.0.eq_ignore_ascii_case("boot")) && files.iter().all(|f| f.0.starts_with(p.as_str()))) {
            files.iter_mut().for_each(|f| f.0 = f.0[p.len()..].to_string());
        }
        c.change(|f| files.iter().try_for_each(|(n, d, kind, space)| f.add(n, d, *kind, *space, seconds)))?;
        c.writes = 0;
        Ok(c)
    }

    fn sync(&mut self, s: &mut State) {
        let mut v = VERSION;
        v.sync(s);
        if v != VERSION {
            return s.fail();
        }
        self.memory.sync(s);
        self.cpu.sync(s);
        self.bus.sync(s);
    }

    /// A ROM from a file: the QL's own 48K, or a cartridge's 16K.
    fn read_rom(path: &str, most: usize) -> Result<Arc<Vec<u8>>, String> {
        let d = std::fs::read(path).map_err(|e| format!("The ROM can’t be read: {e}"))?;
        if d.is_empty() || d.len() > most || d.len() < 0x400 {
            return Err(format!("That ROM’s {}K: this one should be {}K.", d.len().div_ceil(1024), most / 1024));
        }
        Ok(Arc::new(d))
    }
}

/// A QL's own ROM: where its stack is and where it starts make sense.
fn is_system(d: &[u8]) -> bool {
    let long = |i: usize| u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
    (0x8000..=0x1_0000).contains(&d.len()) && (0x2_0000..=0x4_0000).contains(&long(0)) && long(0) & 1 == 0 && (0x100..0xC000).contains(&long(4)) && long(4) & 1 == 0
}
fn is_cartridge(d: &[u8]) -> bool {
    d.starts_with(&[0x4A, 0xFB, 0, 1]) && d.len() <= CARTRIDGE
}

impl Computer for Ql {
    fn model(&self) -> Model {
        Model::Ql
    }

    fn hz(&self) -> u64 {
        HZ
    }
    fn now(&self) -> u64 {
        self.bus.now
    }
    fn frame_cycles(&self) -> u64 {
        FRAME
    }
    fn step(&mut self) {
        self.one();
    }
    fn run(&mut self, target: u64, frame: bool) -> Stop {
        if frame {
            self.bus.picture.ready = false;
        }
        while self.bus.now < target {
            self.cpu.step(&mut self.bus);
            if self.bus.now >= self.bus.next {
                self.bus.events();
                if frame && self.bus.picture.ready {
                    self.bus.picture.ready = false;
                    return Stop::Frame;
                }
            }
        }
        Stop::Done
    }
    fn power_cycle(&mut self) {
        let old = std::mem::replace(&mut self.bus, Bus::new());
        let b = &mut self.bus;
        // (Time goes on, and so do the things that aren't the machine.)
        (b.picture.number, b.volume, b.watch, b.printer, b.input) = (old.picture.number, old.volume, old.watch, old.printer, old.input);
        (b.mdv.drives, b.sound) = (old.mdv.drives, old.sound);
        b.ram_top = RAM + self.memory as usize * 1024;
        b.start_at(old.now);
        b.io.clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| (t.as_secs() as i64 + EPOCH + self.zone) as u32);
        b.io.clock_at = old.now;
        b.start_key = self.display;
        self.fit();
        self.cpu = Cpu::new(m68k::Model::M68000, false);
        self.cpu.reset(&mut self.bus);
    }
    fn reset(&mut self) {
        self.bus.typist.stop();
        self.bus.start_key = 0;
        self.bus.reset_chips();
        self.cpu.reset(&mut self.bus);
    }
    fn boot_seconds(&self) -> f64 {
        // It tests its memory, then waits eleven seconds for someone to press F1 or F2.
        let testing = 3.6 + (self.memory - 128) as f64 * 0.011;
        testing + if self.display == 0 { 13.5 } else { 4.0 }
    }
    fn is_loading(&self) -> bool {
        self.bus.typist.busy() || self.bus.start_key != 0 || self.bus.mdv.running() || self.bus.ipc.heard.iter().any(|h| !h.is_empty())
    }

    fn picture(&self) -> &Picture {
        &self.bus.picture
    }
    fn picture_mut(&mut self) -> &mut Picture {
        &mut self.bus.picture
    }
    fn compose(&mut self) {
        self.bus.draw_all();
    }
    fn scanline(&self) -> u32 {
        self.bus.line
    }
    fn scanlines(&self) -> u32 {
        LINES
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
        self.typed(t);
    }
    fn is_typing(&self) -> bool {
        self.bus.typist.busy()
    }
    fn stop_typing(&mut self) {
        self.bus.typist.stop();
    }
    fn screen_text(&self) -> Vec<String> {
        self.bus.screen_text()
    }
    fn printer(&mut self) -> &mut Printer {
        &mut self.bus.printer
    }
    fn lights(&mut self) -> u32 {
        let m = &self.bus.mdv;
        let io = &self.bus.io;
        (m.selected as u32 & 3) << 2
            | ((m.running() && io.mctrl & mdv::WRITE != 0) as u32) << 4
            | (self.bus.typist.busy() as u32) << 5
            | (m.running() as u32) << 6
            | ((io.full && io.tctrl & 0x18 != 0x10 || io.net_out() || io.net_in || self.bus.ipc.heard.iter().any(|h| !h.is_empty())) as u32) << 8
    }

    fn pc(&self) -> u32 {
        self.cpu.pc & (SPACE as u32 - 1)
    }
    fn sp(&self) -> u32 {
        self.cpu.a[7]
    }
    fn interrupts(&self) -> u64 {
        self.cpu.interrupts
    }
    fn register(&self, name: &str) -> Option<u32> {
        let n = name.to_lowercase();
        let c = &self.cpu;
        let b = n.as_bytes();
        if b.len() == 2 && matches!(b[0], b'd' | b'a') && (b'0'..=b'7').contains(&b[1]) {
            let i = (b[1] - b'0') as usize;
            return Some(if b[0] == b'd' { c.d[i] } else { c.a[i] });
        }
        Some(match n.as_str() {
            "pc" => self.pc(),
            "sp" => c.a[7],
            "sr" => c.sr() as u32,
            "ccr" => c.ccr() as u32,
            "usp" => c.stacks().0,
            "ssp" => c.stacks().1,
            "line" | "scanline" => self.bus.line,
            "frame" => self.bus.frames as u32,
            "mode" => if self.bus.mc_stat & MODE_8 != 0 { 8 } else { 4 },
            "mc_stat" => self.bus.mc_stat as u32,
            _ => return None,
        })
    }
    fn set_register(&mut self, name: &str, value: u32) -> bool {
        let n = name.to_lowercase();
        let b = n.as_bytes();
        if b.len() == 2 && matches!(b[0], b'd' | b'a') && (b'0'..=b'7').contains(&b[1]) {
            let i = (b[1] - b'0') as usize;
            if b[0] == b'd' {
                self.cpu.d[i] = value;
            } else {
                self.cpu.a[i] = value;
            }
            return true;
        }
        match n.as_str() {
            "pc" => self.cpu.set_pc(&mut self.bus, value),
            "sp" => self.cpu.a[7] = value,
            "sr" => self.cpu.set_sr(value as u16),
            "ccr" => self.cpu.set_ccr(value as u16),
            "usp" => self.cpu.set_stack(0, value),
            "ssp" => self.cpu.set_stack(1, value),
            _ => return false,
        }
        true
    }
    fn registers(&self) -> Value {
        let c = &self.cpu;
        let mut v = json!({"pc": self.pc(), "sr": c.sr(), "usp": c.stacks().0, "ssp": c.stacks().1});
        for i in 0..8 {
            v[format!("d{i}")] = json!(c.d[i]);
            v[format!("a{i}")] = json!(c.a[i]);
        }
        let flags: String = [(c.t1, 'T'), (c.s, 'S'), (c.x, 'X'), (c.n, 'N'), (c.z, 'Z'), (c.v, 'V'), (c.c, 'C')].iter().map(|(on, l)| if *on { *l } else { '-' }).collect();
        v["flags"] = json!(format!("{flags} I{}", c.mask));
        v
    }
    fn trace_line(&self) -> String {
        let c = &self.cpu;
        let l = |r: &[u32]| r.iter().map(|v| format!("{v:08X}")).collect::<Vec<_>>().join(" ");
        format!("D {} A {} SR {:04X}", l(&c.d), l(&c.a), c.sr())
    }
    fn instruction(&self, at: u32, name: &dyn Fn(u32) -> Option<String>) -> Instruction {
        disasm::instruction(at, &|a| self.bus.word(a), name)
    }
    fn call_stack(&self) -> Vec<CallFrame> {
        let mut out = vec![CallFrame { pc: self.pc(), sp: self.cpu.a[7], function: 0 }];
        let mut sp = self.cpu.a[7];
        let none = |_: u32| None;
        for _ in 0..1024 {
            if sp & 1 != 0 || sp < RAM as u32 || sp as usize + 4 > self.bus.ram_top || out.len() > 60 {
                break;
            }
            let ret = self.bus.long(sp);
            // It's a return address if there's a call before it.
            let call = (ret & 1 == 0 && ret >= 8 && (ret as usize) < self.bus.ram_top).then(|| [2, 4, 6].into_iter().find_map(|n| {
                let op = self.bus.word(ret - n);
                (op >> 8 == 0x61 || op & 0xFFC0 == 0x4E80).then(|| self.instruction(ret - n, &none)).filter(|i| i.is_call && i.bytes.len() as u32 == n).map(|i| (n, i.target.unwrap_or(0)))
            })).flatten();
            if let Some((n, function)) = call {
                out.last_mut().unwrap().function = function;
                out.push(CallFrame { pc: ret - n, sp, function: 0 });
                sp += 4;
            } else {
                sp += 2;
            }
        }
        out
    }

    fn address_space(&self) -> u32 {
        SPACE as u32
    }
    fn peek(&self, a: u32) -> u8 {
        self.bus.peek(a as usize)
    }
    fn poke(&mut self, a: u32, v: u8) -> bool {
        let a = a as usize & (SPACE - 1);
        let ram = (RAM..self.bus.ram_top).contains(&a);
        if ram {
            self.bus.mem[a] = v;
            // (The processor's read a little way ahead.)
            let pc = self.cpu.pc as usize & (SPACE - 1);
            if (pc..pc + 4).contains(&a) && !self.cpu.stopped {
                self.cpu.set_pc(&mut self.bus, pc as u32);
            }
        }
        ram
    }
    fn regions(&self) -> Vec<Region> {
        let r = |name: &str, start: usize, end: usize, writable| Region { name: name.into(), start: start as u32, length: (end - start) as u32, writable };
        let mut l = vec![
            r("ROM", 0, ROM, false), r("ROM cartridge", ROM, ROM + CARTRIDGE, false), r("Hardware", 0x1_8000, 0x1_C000, false),
            r("Screen", RAM, 0x2_8000, true), r("RAM", 0x2_8000, 0x4_0000, true),
        ];
        if self.bus.ram_top > 0x4_0000 {
            l.push(r("Expansion RAM", 0x4_0000, self.bus.ram_top, true));
        }
        l
    }
    fn place(&self, a: u32) -> String {
        match a as usize & (SPACE - 1) {
            0..ROM => "ROM",
            ROM..0x1_0000 => if self.cartridge.is_some() { "ROM cartridge" } else { "Empty" },
            0x1_8000..0x1_C000 => "Hardware",
            RAM..0x2_8000 => "Screen",
            a if a >= RAM && a < self.bus.ram_top.min(0x4_0000) => "RAM",
            a if a >= RAM && a < self.bus.ram_top => "Expansion RAM",
            _ => "Empty",
        }.into()
    }
    fn is_rom(&self, a: u32) -> bool {
        (a as usize & (SPACE - 1)) < 0x1_0000
    }
    fn watch(&mut self) -> &mut Option<Box<Watch>> {
        &mut self.bus.watch
    }
    fn port_name(&self, port: u32) -> String {
        let a = 0x1_8000 | port & 0x63;
        symbols::REGISTERS.iter().filter(|r| r.0 >= 0x1_8000 && r.0 < 0x1_C000).rev().find(|r| r.0 == a || r.0 == 0x1_8000 && a < 0x1_8004).map_or(String::new(), |r| r.2.to_string())
    }
    fn system_symbols(&self) -> Vec<(u32, String)> {
        let mut out: Vec<(u32, String)> = symbols::REGISTERS.iter().map(|r| (r.0, r.1.to_string())).collect();
        // (Asked before it's started, too, when they'll be in the usual place.)
        let sv = self.bus.system().unwrap_or(0x2_8000);
        out.extend(symbols::VARIABLES.iter().map(|(o, n)| (sv + o, n.to_string())));
        // (They're the same places in every QL's ROM.)
        out.extend(symbols::vectors(&|a| self.bus.word(a)).into_iter().filter(|v| v.1 >= 0x100 && v.1 < 0x1_0000).map(|(n, a)| (a, n)));
        out
    }

    fn hardware(&self) -> Value {
        let b = &self.bus;
        let io = &b.io;
        let pending: Vec<&str> = ["gap", "8049", "transmit", "frame", "external"].iter().enumerate().filter(|(i, _)| io.pending >> i & 1 != 0).map(|(_, n)| *n).collect();
        let on: Vec<&str> = [(0x80, "transmit"), (0x40, "8049"), (0x20, "gap")].iter().filter(|(m, _)| io.mask & m != 0).map(|(_, n)| *n).collect();
        let t = io.seconds(b.now);
        let to = ["serial 1", "serial 2", "Microdrive", "network"][io.tctrl as usize >> 3 & 3];
        json!({
            "zx8301": {
                "name": "ZX8301: display and memory", "control": b.mc_stat, "mode": if b.mc_stat & MODE_8 != 0 { 8 } else { 4 }, "size": if b.mc_stat & MODE_8 != 0 { "256 × 256, eight colours" } else { "512 × 256, four colours" },
                "screen": if b.mc_stat & SECOND_SCREEN != 0 { 0x28000 } else { 0x20000 }, "blank": b.mc_stat & BLANK != 0, "line": b.line, "clockInLine": b.now - b.line_start,
            },
            "zx8302": {
                "name": "ZX8302: peripherals", "transmitControl": io.tctrl, "transmitTo": to, "baud": io.baud(), "transmitData": io.tdata, "transmitFull": io.full,
                "bytesSent": io.sent, "microdriveControl": io.mctrl, "interruptsPending": pending, "interruptsOn": on, "clock": t, "time": date(t), "networkOut": io.net_out(), "networkIn": io.net_in,
            },
            "8049": {
                "name": "8049: keyboard, sound and serial input", "rows": b.ipc.rows, "serial1Open": b.ipc.open[0], "serial2Open": b.ipc.open[1], "serial1Waiting": b.ipc.heard[0].len(), "serial2Waiting": b.ipc.heard[1].len(),
            },
            "sound": b.ipc.beep.describe(),
            "microdrives": {
                "name": "Microdrives", "running": b.mdv.current().map(|d| format!("mdv{}_", d + 1)), "gap": b.mdv.gap, "byteReady": b.mdv.ready, "byte": b.mdv.byte,
                "drives": (0..8).filter(|d| *d < 2 || b.mdv.drives[*d].cartridge.is_some()).map(|d| json!({"drive": format!("mdv{}_", d + 1), "cartridge": b.mdv.drives[d].cartridge.is_some()})).collect::<Vec<_>>(),
            },
            "memory": {"name": "Memory", "ram": (b.ram_top - RAM) / 1024, "cartridge": self.cartridge.is_some()},
        })
    }
    fn configuration(&self) -> Value {
        json!({"memory": self.memory, "rom": self.rom_path, "cartridge": self.cartridge_path, "display": DISPLAYS[self.display as usize].0})
    }
    fn options(&self) -> Value {
        json!([
            {"id": "memory", "name": "Memory", "about": "More plugs into the expansion port on the left, where nothing slows it down.", "kind": "choice", "choices": MEMORY.iter().map(|m| json!({"id": m.0, "name": m.1})).collect::<Vec<_>>(), "value": self.memory},
            {"id": "display", "name": "Display", "about": "It asks each time it’s switched on. This can press the key for you.", "kind": "choice", "choices": DISPLAYS.iter().map(|d| json!({"id": d.0, "name": d.1})).collect::<Vec<_>>(), "value": DISPLAYS[self.display as usize].0},
            {"id": "rom", "name": "System ROM", "about": "Minerva, unless you have another: JS, JM or a national one, in a 48K file.", "kind": "rom", "value": self.rom_path},
            {"id": "cartridge", "name": "ROM cartridge", "about": "Up to 16K in the slot at the back, such as Toolkit II.", "kind": "rom", "value": self.cartridge_path},
        ])
    }
    fn configure(&mut self, a: &Value) -> Result<bool, String> {
        let (mut memory, mut rom, mut cartridge) = (self.memory, self.rom.clone(), self.cartridge.clone());
        let (mut rom_path, mut cartridge_path) = (self.rom_path.clone(), self.cartridge_path.clone());
        if !a["memory"].is_null() {
            let m = a["memory"].as_u64().or_else(|| a["memory"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0) as u32;
            memory = MEMORY.iter().find(|x| x.0 == m).ok_or("A QL here has 128, 384, 640 or 896K.")?.0;
        }
        let mut display = self.display;
        if let Some(d) = a["display"].as_str() {
            display = DISPLAYS.iter().position(|x| x.0 == d).ok_or("The display’s one of ask, monitor and tv.")? as u8;
        }
        let path = |v: &Value| v.as_str().unwrap_or("").to_string();
        if a.get("cartridge").is_some() && path(&a["cartridge"]) != cartridge_path {
            cartridge_path = path(&a["cartridge"]);
            cartridge = if cartridge_path.is_empty() { None } else { Some(Ql::read_rom(&cartridge_path, CARTRIDGE)?) };
        }
        if a.get("rom").is_some() && path(&a["rom"]) != rom_path {
            rom_path = path(&a["rom"]);
            rom = self.minerva.clone();
            if !rom_path.is_empty() {
                let d = Ql::read_rom(&rom_path, 0x1_0000)?;
                if !is_system(&d) {
                    return Err("That isn’t a QL’s ROM.".into());
                }
                rom = d;
            }
        }
        // (That's only for next time it's switched on.)
        self.display = display;
        if (memory, &rom_path, &cartridge_path) == (self.memory, &self.rom_path, &self.cartridge_path) {
            return Ok(false);
        }
        (self.memory, self.rom, self.cartridge, self.rom_path, self.cartridge_path) = (memory, rom, cartridge, rom_path, cartridge_path);
        self.power_cycle();
        Ok(true)
    }
    fn settings(&mut self, a: &Value) -> Value {
        if let Some(m) = a["mutedChannels"].as_u64() {
            self.muted = m & 8 != 0;
            self.bus.volume = if self.muted { 0.0 } else { 1.0 };
        }
        if let Some(z) = a["timeZone"].as_i64() {
            // (Minutes from Greenwich: the machine's clock is what the wall's says.)
            let z = z.clamp(-1440, 1440) * 60;
            self.bus.io.clock = self.bus.io.clock.wrapping_add((z - self.zone) as u32);
            self.zone = z;
        }
        json!({"mutedChannels": if self.muted { 8 } else { 0 }, "timeZone": self.zone / 60})
    }

    fn basic_line(&self) -> Option<u32> {
        self.bus.running()
    }
    fn statement(&self) -> Option<Statement> {
        if Some(self.pc()) == self.hooks.statement { self.bus.statement() } else { None }
    }
    fn basic_error(&self) -> Option<String> {
        if Some(self.pc()) != self.hooks.error {
            return None;
        }
        let e = self.cpu.d[0] as i32;
        self.bus.statement()?;
        // (-1's a break, which isn't the program's fault.)
        match e {
            0 | -1 => None,
            -21..=-2 => Some(basic::ERRORS[(-e - 1) as usize].into()),
            _ => Some("An error of a program’s own".into()),
        }
    }
    fn basic_depth(&self) -> u32 {
        self.bus.returns()
    }
    fn listing(&self) -> Vec<BasicLine> {
        self.bus.listing()
    }
    /// It's sent down serial port 2, which the QL loads it from: the ROM makes sense of it, and everything's kept as it likes it.
    fn set_listing(&mut self, text: &str) -> Result<usize, String> {
        self.prompt()?;
        let d = Ql::numbered(text);
        self.bus.typist.stop();
        self.bus.ipc.heard[1].clear();
        if d.is_empty() {
            self.typed("NEW\n");
        } else {
            self.typed("LOAD SER2Z\n");
            self.bus.ipc.heard[1].extend(&d);
            self.bus.ipc.heard[1].push_back(26);
        }
        let long = 20.0 + d.len() as f64 / 200.0;
        self.until(3.0, |q| !q.bus.typist.busy());
        self.until(0.5, |_| false);
        let done = self.until(long, |q| q.bus.ipc.heard[1].is_empty() && q.bus.at_prompt());
        if !done {
            self.bus.ipc.heard[1].clear();
            return Err("SuperBASIC didn’t load it.".into());
        }
        let l = self.bus.listing();
        let bad: Vec<String> = l.iter().filter(|l| l.text.starts_with("MISTake")).map(|l| l.number.to_string()).take(8).collect();
        match bad.len() {
            0 => Ok(l.len()),
            1 => Err(format!("SuperBASIC doesn’t understand line {}: it’s marked MISTake.", bad[0])),
            _ => Err(format!("SuperBASIC doesn’t understand lines {}: they’re marked MISTake.", bad.join(", "))),
        }
    }
    fn variables(&self) -> Vec<Variable> {
        self.bus.variables()
    }
    fn run_command(&self) -> &'static str {
        "RUN"
    }

    fn knows(&self, name: &str, data: &[u8]) -> Option<&'static str> {
        let e = extension(name);
        if Cartridge::is(data) {
            return Some("microdrive");
        }
        match e.as_str() {
            "zip" | "qlpak" if crate::zip::is(data) => Some("microdrive"),
            "rom" | "bin" if is_cartridge(data) || is_system(data) => Some("cartridge"),
            "bas" => Some("basic"),
            _ => None,
        }
    }
    fn insert(&mut self, name: &str, data: &[u8], drive: usize, start: bool, _: &Value) -> Answer {
        match self.knows(name, data).ok_or("The QL doesn’t know that sort of file.")? {
            "microdrive" => {
                if drive >= 8 {
                    return Err("There are eight Microdrives, numbered here from 0.".into());
                }
                let c = if Cartridge::is(data) { Cartridge::open(data)? } else { Ql::pack(name, data, self.seconds())? };
                self.bus.mdv.drives[drive].cartridge = Some(Arc::new(c));
                if start {
                    self.power_cycle();
                    // It looks for mdv1_boot once it's been told what sort of screen it has.
                    self.bus.start_key = self.display.max(1);
                }
                let v = self.described(drive);
                let boots = v["files"].as_array().is_some_and(|f| f.iter().any(|f| f["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("boot"))));
                Ok(json!({"title": v["title"], "drive": drive, "boots": boots}))
            }
            "cartridge" => {
                let d = Arc::new(data.to_vec());
                if is_cartridge(data) {
                    (self.cartridge, self.cartridge_path) = (Some(d), name.into());
                } else {
                    (self.rom, self.rom_path) = (d, name.into());
                }
                self.power_cycle();
                Ok(json!({"title": name}))
            }
            _ => {
                if start {
                    self.power_cycle();
                }
                let n = self.set_listing(&String::from_utf8(data.to_vec()).unwrap_or_else(|_| data.iter().map(|b| screen::character(*b)).collect()))?;
                if start {
                    self.typed("RUN\n");
                }
                Ok(json!({"lines": n}))
            }
        }
    }
    fn start_code(&mut self, parts: &[(u32, &[u8])], entry: u32) {
        for (at, d) in parts {
            for (i, b) in d.iter().enumerate() {
                let a = (*at as usize + i) & (SPACE - 1);
                if (RAM..self.bus.ram_top).contains(&a) {
                    self.bus.mem[a] = *b;
                }
            }
        }
        self.cpu.set_pc(&mut self.bus, entry);
    }
    fn deck(&mut self) -> Option<&mut Deck> {
        None
    }
    fn drive(&mut self, a: &Value) -> Answer {
        let n = self.slot(a)?;
        let seconds = self.seconds();
        let name = |k: &str| a[k].as_str().filter(|s| !s.is_empty()).ok_or_else(|| format!("It needs “{k}”."));
        let c = &mut self.bus.mdv.drives[n].cartridge;
        let empty = "There’s no cartridge in that Microdrive.";
        match a["do"].as_str() {
            None => {}
            Some("eject") => *c = None,
            Some("blank") => *c = Some(Arc::new(Cartridge::blank(a["title"].as_str().unwrap_or("Blank"), seconds as u16))),
            Some("protect") => Arc::make_mut(c.as_mut().ok_or(empty)?).protected = a["on"].as_bool().unwrap_or(true),
            Some("save") => {
                let c = c.as_ref().ok_or(empty)?;
                std::fs::write(name("path")?, c.image()).map_err(|e| e.to_string())?;
                return Ok(json!({"writes": c.writes}));
            }
            Some("add") => {
                let from = name("from")?;
                let mut d = std::fs::read(from).map_err(|e| e.to_string())?;
                let file = std::path::Path::new(from).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                let to = a["as"].as_str().or(a["name"].as_str()).map_or_else(|| file.replace('.', "_"), String::from);
                let (mut kind, mut space) = mdv::program(&d);
                if let Some(k) = a["type"].as_u64() {
                    kind = k as u8;
                }
                if let Some(s) = a["dataSpace"].as_u64() {
                    (kind, space) = (kind.max(1), s as u32);
                }
                // Text's in the QL's own characters there, with a line feed after every line.
                if kind == 0 && matches!(extension(&file).as_str(), "bas" | "txt") {
                    if let Ok(t) = String::from_utf8(d.clone()) {
                        d = t.replace("\r\n", "\n").chars().map(screen::byte).collect();
                    }
                }
                Arc::make_mut(c.as_mut().ok_or(empty)?).change(|f| f.add(&to, &d, kind, space, seconds))?;
            }
            Some("extract") => {
                let f = Files::open(c.as_ref().ok_or(empty)?.image())?;
                let e = f.find(name("file")?)?;
                let d = f.read(&e);
                let mut v = json!({"name": e.name, "size": d.len(), "type": e.kind, "dataSpace": e.space});
                if a["text"].as_bool().unwrap_or(false) {
                    v["text"] = json!(d.iter().map(|b| screen::character(*b)).collect::<String>());
                }
                if let Some(to) = a["to"].as_str() {
                    std::fs::write(to, &d).map_err(|e| e.to_string())?;
                    v["path"] = json!(to);
                }
                return Ok(v);
            }
            Some("delete") => Arc::make_mut(c.as_mut().ok_or(empty)?).change(|f| f.delete(name("file")?))?,
            Some("rename") => Arc::make_mut(c.as_mut().ok_or(empty)?).change(|f| f.rename(name("file")?, a["to"].as_str().or(a["as"].as_str()).unwrap_or("")))?,
            Some(x) => return Err(format!("A Microdrive can’t “{x}”.")),
        }
        Ok(self.described(n))
    }
    fn drive_writes(&self, drive: usize) -> u64 {
        self.bus.mdv.drives.get(drive).and_then(|d| d.cartridge.as_ref()).map_or(0, |c| c.writes)
    }
    fn drive_image(&self, drive: usize) -> Option<Vec<u8>> {
        self.bus.mdv.drives.get(drive)?.cartridge.as_ref().map(|c| c.image())
    }
    fn save_snapshot(&mut self, _: &str) -> Result<Vec<u8>, String> {
        Err("There’s no usual kind of snapshot for a QL. Save its state instead.".into())
    }

    fn save_state(&mut self) -> Vec<u8> {
        let mut s = State::saver();
        self.sync(&mut s);
        s.finish()
    }
    fn load_state(&mut self, d: &[u8]) -> Result<(), String> {
        let old = self.save_state();
        let mut s = State::loader(d);
        self.sync(&mut s);
        if !s.complete() || !MEMORY.iter().any(|m| m.0 == self.memory) || self.bus.ram_top != RAM + self.memory as usize * 1024 {
            self.sync(&mut State::loader(&old));
            return Err("That isn’t a QL’s state.".into());
        }
        Ok(())
    }
    fn parts(&self) -> Parts {
        let mut p: Parts = vec![Some(self.rom.clone()), self.cartridge.clone().map(|c| c as _)];
        p.extend(self.bus.mdv.drives.iter().map(|d| d.cartridge.clone().map(|c| c as _)));
        p
    }
    fn set_parts(&mut self, p: &Parts) {
        let part = |i: usize| p.get(i).and_then(|p| p.clone());
        if let Some(r) = part(0).and_then(|r| r.downcast::<Vec<u8>>().ok()) {
            self.rom = r;
        }
        self.cartridge = part(1).and_then(|r| r.downcast::<Vec<u8>>().ok());
        for (i, d) in self.bus.mdv.drives.iter_mut().enumerate() {
            d.cartridge = part(2 + i).and_then(|c| c.downcast::<Cartridge>().ok());
        }
        self.fit();
    }

    fn net_out(&self) -> bool {
        self.bus.io.net_out()
    }
    fn set_net_in(&mut self, level: bool) {
        self.bus.io.net_in = level;
    }
}

/// QDOS's seconds as a date.
fn date(t: u32) -> String {
    let (days, s) = (t / 86_400, t % 86_400);
    let (mut y, mut d) = (1961, days);
    let leap = |y: u32| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    while d >= 365 + leap(y) as u32 {
        d -= 365 + leap(y) as u32;
        y += 1;
    }
    let mut m = 0;
    let lengths = [31, 28 + leap(y) as u32, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    while d >= lengths[m] {
        d -= lengths[m];
        m += 1;
    }
    format!("{y}-{:02}-{:02} {:02}:{:02}:{:02}", m + 1, d + 1, s / 3600, s / 60 % 60, s % 60)
}

/// Whether a ZIP's a QL's files, to be put on a cartridge, rather than having one in it.
pub fn is_zip(d: &[u8]) -> bool {
    let Ok(l) = mdv::zipped(d) else { return false };
    let boot = |n: &str| n.eq_ignore_ascii_case("boot") || n.to_lowercase().ends_with("_boot");
    l.iter().any(|f| f.2 == 1 && f.3 > 0 || boot(&f.0)) && !l.iter().any(|f| Cartridge::is(&f.1))
}

/// What's in a file of this family's own kinds, for "look": {"kind", …}. None if it isn't one.
pub fn look(name: &str, data: &[u8]) -> Option<Value> {
    if Cartridge::is(data) {
        let mut v = Files::open(data.to_vec()).map_or_else(|_| json!({"format": "Unformatted", "files": []}), |f| f.describe());
        v["kind"] = json!("microdrive");
        return Some(v);
    }
    let zip = crate::zip::is(data) && matches!(extension(name).as_str(), "zip" | "qlpak");
    if zip {
        let l = mdv::zipped(data).ok()?;
        return Some(json!({"kind": "microdrive", "format": "ZIP", "files": l.iter().map(|(n, d, k, s)| json!({"name": n, "size": d.len(), "type": k, "dataSpace": s})).collect::<Vec<_>>()}));
    }
    if extension(name) == "rom" && (is_system(data) || is_cartridge(data)) {
        return Some(json!({"kind": "cartridge", "system": is_system(data), "size": data.len()}));
    }
    None
}
