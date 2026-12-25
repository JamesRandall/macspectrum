//! What every Sinclair computer here has in common, as the session, the
//! debugger, rewind and the agents see it. They drive a `dyn Computer`; how
//! the inner loop goes is each machine's own business.

use crate::disasm::Instruction;
use crate::tape::Deck;
use serde_json::Value;
use std::any::Any;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Model {
    Zx80,
    Zx81,
    Ts1000,
    Spectrum16,
    Spectrum48,
    SpectrumPlus,
    Spectrum128,
    Plus2,
    Plus2A,
    Plus3,
    Ql,
}
pub struct ModelInfo {
    pub model: Model,
    /// As commands and files name it.
    pub id: &'static str,
    pub name: &'static str,
    pub year: u16,
    pub family: Family,
    pub about: &'static str,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    /// The ZX80, ZX81 and Timex Sinclair 1000.
    Zx81,
    Spectrum,
    Ql,
}
impl Family {
    pub fn id(self) -> &'static str {
        match self {
            Family::Zx81 => "zx81",
            Family::Spectrum => "spectrum",
            Family::Ql => "ql",
        }
    }
}
pub const MODELS: [ModelInfo; 11] = [
    ModelInfo { model: Model::Zx80, id: "zx80", name: "ZX80", year: 1980, family: Family::Zx81, about: "1K of memory and integer BASIC. The screen blinks when it thinks." },
    ModelInfo { model: Model::Zx81, id: "zx81", name: "ZX81", year: 1981, family: Family::Zx81, about: "Four chips, floating point, and SLOW mode. With the 16K RAM pack, which never wobbles." },
    ModelInfo { model: Model::Ts1000, id: "ts1000", name: "Timex Sinclair 1000", year: 1982, family: Family::Zx81, about: "The American ZX81, with 2K and a 60 Hz picture." },
    ModelInfo { model: Model::Spectrum16, id: "16k", name: "ZX Spectrum 16K", year: 1982, family: Family::Spectrum, about: "The cheaper one: all its memory’s shared with the screen." },
    ModelInfo { model: Model::Spectrum48, id: "48k", name: "ZX Spectrum 48K", year: 1982, family: Family::Spectrum, about: "Rubber keys, eight colours and most of the games." },
    ModelInfo { model: Model::SpectrumPlus, id: "plus", name: "ZX Spectrum+", year: 1984, family: Family::Spectrum, about: "A 48K with a proper keyboard and a reset button." },
    ModelInfo { model: Model::Spectrum128, id: "128k", name: "ZX Spectrum 128", year: 1985, family: Family::Spectrum, about: "128K, three-channel sound and a menu." },
    ModelInfo { model: Model::Plus2, id: "plus2", name: "ZX Spectrum +2", year: 1986, family: Family::Spectrum, about: "Amstrad’s first: a 128 with a tape deck built in." },
    ModelInfo { model: Model::Plus2A, id: "plus2a", name: "ZX Spectrum +2A", year: 1987, family: Family::Spectrum, about: "The black +2: the +3’s circuit board, without the disc." },
    ModelInfo { model: Model::Plus3, id: "plus3", name: "ZX Spectrum +3", year: 1987, family: Family::Spectrum, about: "3-inch discs, and CP/M if you have it." },
    ModelInfo { model: Model::Ql, id: "ql", name: "Sinclair QL", year: 1984, family: Family::Ql, about: "A 68008, two Microdrives, SuperBASIC and multitasking." },
];
impl Model {
    pub fn info(self) -> &'static ModelInfo {
        MODELS.iter().find(|m| m.model == self).unwrap()
    }
    pub fn named(n: &str) -> Option<Model> {
        let l = n.trim().to_lowercase();
        MODELS.iter().find(|m| m.id == l || m.name.to_lowercase() == l).map(|m| m.model)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stop {
    /// It ran for as long as it was asked.
    Done,
    Frame,
    Debugger,
}

/// What the picture's drawn into. Any size: the host scales it to a television's shape.
#[derive(Clone, Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// How wide a pixel is for its height, on the television or monitor.
    pub aspect: f32,
    /// R, G, B, A in memory order.
    pub pixels: Vec<u32>,
    pub number: u64,
    /// A frame's been finished since this was last cleared.
    pub ready: bool,
}
impl Picture {
    pub fn new(width: usize, height: usize, aspect: f32) -> Picture {
        Picture { width, height, aspect, pixels: vec![0xFF00_0000; width * height], number: 0, ready: false }
    }
}
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | (b as u32) << 16 | (g as u32) << 8 | r as u32
}

/// Rows of keys held down (a key's code is its row times 16, and its bit),
/// then what else a person moves. Rows 0 to 7 are the keyboard; 8 and 9 the
/// joysticks: up, down, left, right, fire, and second fire from bit 0.
/// MOUSE_X and MOUSE_Y count, going round; BUTTONS has left in bit 0, right in 1.
pub type Input = [u8; INPUT];
pub const INPUT: usize = 13;
pub const JOYSTICK: usize = 8;
pub const MOUSE_X: usize = 10;
pub const MOUSE_Y: usize = 11;
pub const BUTTONS: usize = 12;

/// Something watched happened.
#[derive(Clone, Copy, Debug)]
pub struct Access {
    pub address: u32,
    pub value: u32,
    pub was: u32,
    pub write: bool,
    pub io: bool,
}
pub const WATCH_READ: u8 = 1;
pub const WATCH_WRITE: u8 = 2;
/// A mark for each byte the CPU can address, or its address modulo that. The
/// machine pushes to `hits` when a marked byte's used; the debugger takes them after each instruction.
#[derive(Default)]
pub struct Watch {
    pub marks: Vec<u8>,
    pub io: bool,
    pub hits: Vec<Access>,
}
impl Watch {
    #[inline(never)]
    pub fn note(&mut self, address: u32, value: u32, was: u32, write: bool, io: bool) {
        let bit = if write { WATCH_WRITE } else { WATCH_READ };
        if if io { self.io } else { self.marks.get(address as usize).is_some_and(|m| m & bit != 0) } {
            self.hits.push(Access { address, value, was, write, io });
        }
    }
}

/// 44.1 kHz, left and right.
pub const OUTPUT_RATE: f64 = 44_100.0;
#[derive(Clone, Default)]
pub struct Sound {
    pub output: Vec<i16>,
    /// How loud each channel's been since last asked, 0 to 1: three of the sound chip's, then the beeper.
    pub levels: [f32; 4],
    sum: [f32; 2],
    count: f32,
    phase: f64,
    dc: [f32; 2],
}
impl Sound {
    /// So many of the machine's clocks at a level, -1 to 1 or so. `per` is output samples to a clock.
    #[inline]
    pub fn add(&mut self, left: f32, right: f32, clocks: f32, per: f64) {
        self.sum[0] += left * clocks;
        self.sum[1] += right * clocks;
        self.count += clocks;
        self.phase += per * clocks as f64;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            for c in 0..2 {
                let v = self.sum[c] / self.count;
                // The speaker doesn't follow a steady level.
                self.dc[c] += (v - self.dc[c]) * 0.0012;
                self.output.push(((v - self.dc[c]) * 15000.0).clamp(-32768.0, 32767.0) as i16);
            }
            (self.sum, self.count) = ([0.0; 2], 0.0);
            // (Nobody's listening.)
            if self.output.len() > 1 << 18 {
                self.output.clear();
            }
        }
    }
}

pub struct CallFrame {
    pub pc: u32,
    /// Where it was called, on the stack.
    pub sp: u32,
    /// What was called: 0 if it can't be told.
    pub function: u32,
}

/// Memory a debugger can look at. `peek` and `poke` take these addresses.
pub struct Region {
    pub name: String,
    pub start: u32,
    pub length: u32,
    pub writable: bool,
}

/// Things put in the machine which aren't in its state, as they're big and seldom
/// change: tape, discs, cartridges and ROMs. Rewind and snapshots keep them beside it.
pub type Parts = Vec<Option<Arc<dyn Any + Send + Sync>>>;

/// A line of BASIC.
pub struct BasicLine {
    pub number: u32,
    pub address: u32,
    pub text: String,
}
pub struct Variable {
    pub name: String,
    pub value: String,
    pub address: u32,
    pub kind: &'static str,
}
/// BASIC's about to run a statement.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Statement {
    pub line: u32,
    /// Which in the line, from 1.
    pub number: u32,
}

/// What's printed: characters to a printer, or a ZX Printer's rows of dots.
#[derive(Clone, Debug, PartialEq)]
pub enum Printed {
    Byte(u8),
    /// 256 dots, the first the top bit of the first byte; 1 is black.
    Dots([u8; 32]),
}
#[derive(Default)]
pub struct Printer {
    pub kept: Vec<Printed>,
    pub total: u64,
}
impl Printer {
    pub fn put(&mut self, p: Printed) {
        self.kept.push(p);
        self.total += 1;
        if self.kept.len() > 1 << 20 {
            self.kept.drain(..1 << 19);
        }
    }
}

pub type Answer = Result<Value, String>;

pub trait Computer: Send {
    fn model(&self) -> Model;

    // MARK: Time

    /// The CPU's clock, which `now` counts.
    fn hz(&self) -> u64;
    fn now(&self) -> u64;
    /// Clocks in a frame.
    fn frame_cycles(&self) -> u64;
    /// One instruction, or taking one interrupt.
    fn step(&mut self);
    /// Runs until a time, or until a frame ends if asked (clearing `picture.ready`).
    /// This is the hot loop: each machine's own.
    fn run(&mut self, target: u64, frame: bool) -> Stop;
    /// Off and on again: memory's forgotten.
    fn power_cycle(&mut self);
    /// The reset button.
    fn reset(&mut self);
    /// How long BASIC takes to be ready for typing after switching on, in seconds.
    fn boot_seconds(&self) -> f64;
    /// Waiting on something slow that nobody would mind hurrying: a tape, or typing.
    fn is_loading(&self) -> bool;

    // MARK: What it shows, and hears

    fn picture(&self) -> &Picture;
    fn picture_mut(&mut self) -> &mut Picture;
    /// Draws up to where the beam is, for a picture while it's stopped.
    fn compose(&mut self);
    /// The line of the frame the beam's on.
    fn scanline(&self) -> u32;
    fn scanlines(&self) -> u32;
    fn sound(&mut self) -> &mut Sound;
    fn input(&self) -> Input;
    fn set_input(&mut self, i: Input);
    /// Types text as if at the keyboard. A \u{1} waits half a second.
    fn type_text(&mut self, t: &str);
    fn is_typing(&self) -> bool;
    fn stop_typing(&mut self);
    /// The characters on the screen, a string to a row.
    fn screen_text(&self) -> Vec<String>;
    fn printer(&mut self) -> &mut Printer;
    /// Bits: 0 a tape's running, 1 it's recording, 2 the first drive or Microdrive, 3 the second,
    /// 4 writing, 5 typing, 6 a drive's motor, 7 a program's listening to the tape, 8 the QL's network or serial port.
    fn lights(&mut self) -> u32;

    // MARK: The CPU

    fn pc(&self) -> u32;
    fn sp(&self) -> u32;
    /// Interrupts taken, ever.
    fn interrupts(&self) -> u64;
    /// A register's value by name, or something else about the machine that conditions can use.
    fn register(&self, name: &str) -> Option<u32>;
    fn set_register(&mut self, name: &str, value: u32) -> bool;
    /// All of them, as JSON: numbers by name, with "flags" as text.
    fn registers(&self) -> Value;
    /// A line of the main ones, for traces.
    fn trace_line(&self) -> String;
    fn instruction(&self, at: u32, name: &dyn Fn(u32) -> Option<String>) -> Instruction;
    /// The calls that led here, the innermost first.
    fn call_stack(&self) -> Vec<CallFrame>;

    // MARK: Memory

    /// How much the CPU can address: 64K or 1M.
    fn address_space(&self) -> u32;
    /// Any memory there is, with no side effects. Below `address_space`, it's as the CPU sees it.
    fn peek(&self, a: u32) -> u8;
    /// Changes it. False if it can't be: it's ROM, or not there.
    fn poke(&mut self, a: u32, v: u8) -> bool;
    fn regions(&self) -> Vec<Region>;
    /// What an address is just now, such as "ROM 1" or "Bank 5".
    fn place(&self, a: u32) -> String;
    fn is_rom(&self, a: u32) -> bool;
    fn watch(&mut self) -> &mut Option<Box<Watch>>;
    /// What answers at a port (or on the QL, a hardware register's address).
    fn port_name(&self, port: u32) -> String;
    /// The ROM's own names for places: address and name.
    fn system_symbols(&self) -> Vec<(u32, String)>;

    // MARK: Hardware

    /// Every device's state, as a dictionary of dictionaries, for people to read.
    fn hardware(&self) -> Value;
    /// What's fitted: see `configure`.
    fn configuration(&self) -> Value;
    /// The add-ons this machine can have, for the Hardware window: a list of
    /// {"id", "name", "about", "kind": "switch" | "choice" | "rom", "choices": [{"id", "name"}], "value"}.
    fn options(&self) -> Value;
    /// Changes what's fitted, by the ids in `options`. True if it had to be switched off and on.
    fn configure(&mut self, a: &Value) -> Result<bool, String>;
    /// How it's to behave, which isn't part of the machine: "tapeSound", "fastLoad", "fastDisc", "stereo", "mutedChannels"…
    /// Sets what's given; returns them all.
    fn settings(&mut self, a: &Value) -> Value;

    // MARK: BASIC

    /// Whether BASIC's running a program, and the line.
    fn basic_line(&self) -> Option<u32>;
    /// If the next instruction starts a statement of the program: which.
    /// Asked before every instruction when BASIC's being debugged, so quick to say no.
    fn statement(&self) -> Option<Statement>;
    /// The next instruction reports an error in the program: what it says. As quick to say no.
    fn basic_error(&self) -> Option<String> {
        None
    }
    /// How many subroutines or procedures deep the program is.
    fn basic_depth(&self) -> u32 {
        0
    }
    fn listing(&self) -> Vec<BasicLine>;
    /// Makes text the program BASIC has. The machine's at its prompt. Returns how many lines.
    fn set_listing(&mut self, text: &str) -> Result<usize, String>;
    fn variables(&self) -> Vec<Variable>;
    /// What to type to run the program.
    fn run_command(&self) -> &'static str;

    // MARK: Things to put in it

    /// Whether it knows a file, by its name and contents: what kind it is
    /// ("tape", "disc", "microdrive", "snapshot", "cartridge", "basic", "code"), or None.
    fn knows(&self, name: &str, data: &[u8]) -> Option<&'static str>;
    /// Puts a file in: a tape in the deck, a disc or Microdrive cartridge in `drive`, a snapshot's memory.
    /// With `start`, whatever's needed to run it as a person would, from power on.
    /// `options` is the command's arguments. Says what it was.
    fn insert(&mut self, name: &str, data: &[u8], drive: usize, start: bool, options: &Value) -> Answer;
    /// Puts code in memory and starts it.
    fn start_code(&mut self, parts: &[(u32, &[u8])], entry: u32);
    fn deck(&mut self) -> Option<&mut Deck>;
    /// Discs and Microdrive cartridges: {"do": eject | blank | protect | save | add | extract | delete | rename, "drive", …}.
    /// With no "do", what's in the drive (null if nothing is), with "writes" counting changes.
    fn drive(&mut self, a: &Value) -> Answer;
    /// Goes up when what's in a drive's written to.
    fn drive_writes(&self, drive: usize) -> u64;
    /// The file for what's in a drive.
    fn drive_image(&self, drive: usize) -> Option<Vec<u8>>;
    /// Snapshots in the machine's usual format, by extension: sna, z80, p, o…
    fn save_snapshot(&mut self, extension: &str) -> Result<Vec<u8>, String>;

    // MARK: States

    fn save_state(&mut self) -> Vec<u8>;
    /// Leaves the machine as it was if it can't.
    fn load_state(&mut self, d: &[u8]) -> Result<(), String>;
    fn parts(&self) -> Parts;
    fn set_parts(&mut self, p: &Parts);

    // MARK: A network

    /// The state of the network wire this machine puts out, and hears.
    fn net_out(&self) -> bool {
        false
    }
    fn set_net_in(&mut self, _level: bool) {}
}

/// Finds ROM files.
#[derive(Clone)]
pub struct Roms {
    pub folder: std::path::PathBuf,
}
impl Roms {
    pub fn load(&self, name: &str, size: usize) -> Result<Arc<Vec<u8>>, String> {
        let p = self.folder.join(name);
        let d = std::fs::read(&p).map_err(|e| format!("The ROM {name} can’t be read: {e}"))?;
        if d.len() != size {
            return Err(format!("The ROM {name} should be {size} bytes, and is {}.", d.len()));
        }
        Ok(Arc::new(d))
    }
}

/// Makes a machine, switched on.
pub fn build(model: Model, roms: &Roms) -> Result<Box<dyn Computer>, String> {
    Ok(match model.info().family {
        Family::Spectrum => crate::spectrum::Spectrum::new(model, roms)?,
        Family::Zx81 => crate::zx81::Zx81::new(model, roms)?,
        Family::Ql => crate::ql::Ql::new(model, roms)?,
    })
}
