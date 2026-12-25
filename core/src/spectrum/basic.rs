//! What the debugger wants to know of BASIC, from its system variables.

use super::{files::Kind, Spectrum, KEPT};
use crate::computer::*;
use crate::zxbasic;

const FLAGS: u16 = 0x5C3B;
const ERR_SP: u16 = 0x5C3D;
const PPC: u16 = 0x5C45;
const VARS: u16 = 0x5C4B;
const PROG: u16 = 0x5C53;
const E_LINE: u16 = 0x5C59;

/// From code 0. The 128's own begin at 28.
const REPORTS: [&str; 44] = [
    "OK", "NEXT without FOR", "Variable not found", "Subscript wrong", "Out of memory", "Out of screen", "Number too big", "RETURN without GOSUB", "End of file", "STOP statement", "Invalid argument", "Integer out of range", "Nonsense in BASIC", "BREAK - CONT repeats",
    "Out of DATA", "Invalid file name", "No room for line", "STOP in INPUT", "FOR without NEXT", "Invalid I/O device", "Invalid colour", "BREAK into program", "RAMTOP no good", "Statement lost", "Invalid stream", "FN without DEF", "Parameter error", "Tape loading error",
    "MERGE error", "Wrong file type", "CODE error", "Too many brackets", "File already exists", "Invalid name", "File does not exist", "File does not exist", "Invalid device", "Invalid baud rate", "Invalid note name", "Number too big", "Note out of range", "Out of range", "Too many tied notes", "Bad parameter",
];

impl Spectrum {
    fn memory(&self, from: u16, to: u16) -> Vec<u8> {
        (from..to).map(|a| self.bus.peek(a)).collect()
    }
    pub(super) fn is_running(&self) -> bool {
        let b = &self.bus;
        let sp = b.word(ERR_SP);
        if b.peek(PPC + 1) >= 0x40 || b.peek(FLAGS) & 0x80 == 0 || sp < 0x5C00 || b.word(PROG) < 0x5CB0 {
            return false;
        }
        // An error goes to the main loop, unless the editor's got in first; and then it's for INPUT.
        // (Its stack's in bank 0, whatever's paged in over it just now.)
        let main = |a: u16| if a >= 0xC000 { self.bus.mem[a as usize - 0xC000] } else { b.peek(a) };
        let to = u16::from_le_bytes([main(sp), main(sp.wrapping_add(1))]);
        // (A 128's goes by way of a little code in RAM, which pages the right ROM in.)
        to == 0x1303 || self.bus.is_128() && matches!(to, 0x5B1D | 0x5B3A) || b.peek(0x5C71) & 0x20 != 0
    }
    pub(super) fn line_now(&self) -> Option<u32> {
        (self.is_running() || self.error_now().is_some()).then(|| self.bus.word(PPC) as u32)
    }
    #[inline]
    pub(super) fn statement_now(&self) -> Option<Statement> {
        let b = &self.bus;
        if self.cpu.pc < 0x0F00 || self.cpu.pc > 0x1B80 || self.cpu.pc != self.statements[b.rom_page()] || !b.plain_rom() || b.peek(FLAGS) & 0x80 == 0 || b.peek(PPC + 1) >= 0x40 {
            return None;
        }
        Some(Statement { line: b.word(PPC) as u32, number: b.peek(0x5C47) as u32 })
    }
    #[inline]
    pub(super) fn error_now(&self) -> Option<String> {
        let b = &self.bus;
        if self.cpu.pc != self.reports[b.rom_page()] || self.cpu.pc == 0 || !b.plain_rom() || b.peek(PPC + 1) >= 0x40 {
            return None;
        }
        let n = b.peek(0x5C3A).wrapping_add(1);
        // (Coming to the end, STOP and BREAK aren't mistakes.)
        if matches!(n, 0 | 9 | 13 | 21) {
            return None;
        }
        let c = match n { 0..=9 => b'0' + n, 10..=27 => b'A' + n - 10, _ => b'a' + (n - 28).min(25) } as char;
        Some(format!("{c} {}", REPORTS.get(n as usize).unwrap_or(&"Error")))
    }
    pub(super) fn depth_now(&self) -> u32 {
        // GO SUB's returns are three bytes each, between the error address and RAMTOP.
        (self.bus.word(0x5CB2).wrapping_sub(self.bus.word(ERR_SP)).wrapping_sub(3) / 3).min(20_000) as u32
    }
    pub(super) fn list_now(&self) -> Vec<BasicLine> {
        let (from, to) = (self.bus.word(PROG), self.bus.word(VARS));
        if from < 0x5CB0 || to < from {
            return vec![];
        }
        zxbasic::list(&self.memory(from, to), from as u32, self.bus.is_128())
    }
    pub(super) fn variables_now(&self) -> Vec<Variable> {
        let (from, to) = (self.bus.word(VARS), self.bus.word(E_LINE));
        if from < 0x5CB0 || to < from {
            return vec![];
        }
        zxbasic::variables(&self.memory(from, to), from as u32)
    }

    /// From a 128's menu to its BASIC.
    pub(super) fn leave_menu(&mut self) {
        if self.bus.is_128() && self.is_menu() {
            // The second thing on it, on all of them.
            self.bus.patience = 250;
            self.bus.typist.press(&[0x00, 0x44]);
            self.bus.typist.press(&[0x60]);
            let to = self.now() + self.hz() * 2;
            while self.now() < to && (self.is_menu() || self.bus.typist.busy()) {
                self.step();
            }
            self.wait(0.5);
        }
    }
    pub(super) fn wait(&mut self, seconds: f64) {
        let to = self.now() + (self.hz() as f64 * seconds) as u64;
        self.run(to, false);
    }
    pub(super) fn set_program(&mut self, text: &str) -> Result<usize, String> {
        let p = zxbasic::tokenise(text, self.bus.is_128())?;
        self.leave_menu();
        let at = self.bus.word(PROG);
        if at < 0x5CB0 {
            return Err("BASIC isn’t running: reset it first.".into());
        }
        let vars = at as usize + p.len();
        if vars + 300 > self.bus.word(0x5CB2) as usize {
            return Err("That program’s too big for its memory.".into());
        }
        let b = &mut self.bus;
        // The program, no variables, an empty line being edited, and nothing being worked on.
        for (i, v) in p.iter().chain(&[0x80, 0x0D, 0x80]).enumerate() {
            b.poke(at.wrapping_add(i as u16), *v);
        }
        let vars = vars as u16;
        for (a, v) in [(VARS, vars), (E_LINE, vars + 1), (0x5C5B, vars + 1), (0x5C5D, vars + 1), (0x5C61, vars + 3), (0x5C63, vars + 3), (0x5C65, vars + 3), (0x5C57, at - 1), (0x5C55, at), (0x5C49, 0), (0x5C6C, 0), (0x5C6E, 0)] {
            b.poke(a, v as u8);
            b.poke(a + 1, (v >> 8) as u8);
        }
        Ok(self.list_now().len())
    }
    /// The bytes a Microdrive has before a file, or a disc's header, for a program that's in memory's format.
    pub(super) fn program_of(text: &str, is_128: bool) -> Result<(Kind, Vec<u8>), String> {
        let p = zxbasic::tokenise(text, is_128)?;
        Ok((Kind { kind: 0, first: 0x8000, second: p.len() as u16 }, p))
    }
    pub(super) fn physical(&self, a: u32) -> Option<usize> {
        let at = (a as usize).checked_sub(0x10000)?;
        (at < KEPT || (super::ROM..super::SIZE).contains(&at)).then_some(at)
    }
}
