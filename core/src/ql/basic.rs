//! SuperBASIC, from outside: its program, variables and where it's got to,
//! read from the tables it keeps. They're the same in every ROM; the two places
//! in its interpreter that say a statement's starting or failing are found in Minerva's.

use super::bus::*;
use super::screen::character;
use crate::computer::{BasicLine, Statement, Variable};
use std::sync::Arc;

/// Where things are from A6, which points at its variables. All that's in them is from A6 too.
const PROGRAM: u32 = 0x10;
const NAMES: u32 = 0x18;
const NAME_LIST: u32 = 0x20;
const VALUES: u32 = 0x28;
const RETURNS: u32 = 0x38;
const LINE_NUMBER: u32 = 0x68;
const STATEMENT: u32 = 0x6C;
const GOING: u32 = 0x6D;
const SINGLE: u32 = 0x6F;
const COMMANDS: u32 = 0x84;
const NEXT: u32 = 0x88;

pub const ERRORS: [&str; 21] = [
    "Not complete", "Invalid job", "Out of memory", "Out of range", "Buffer full", "Channel not open", "Not found", "Already exists", "In use", "End of file", "Drive full",
    "Bad name", "Xmit error", "Format failed", "Bad parameter", "Bad or changed medium", "Error in expression", "Overflow", "Not implemented yet", "Read only", "Bad line",
];
const KEYWORDS: [&str; 32] = [
    "", "END", "FOR", "IF", "REPeat", "SELect", "WHEN", "DEFine", "PROCedure", "FuNction", "GO", "TO", "SUB", "", "ERRor", "", "", "RESTORE", "NEXT", "EXIT", "ELSE", "ON", "RETurn", "REMAINDER",
    "DATA", "DIM", "LOCal", "LET", "THEN", "STEP", "REMark", "MISTake",
];
const SYMBOLS: [&str; 10] = ["", "=", ":", "#", ",", "(", ")", "{", "}", " "];
const OPERATORS: [&str; 23] = ["", "+", "-", "*", "/", ">=", ">", "==", "=", "<>", "<=", "<", "||", "&&", "^^", "^", "&", "OR", "AND", "XOR", "MOD", "DIV", "INSTR"];
const MONADIC: [&str; 5] = ["", "-", "+", "~~", "NOT"];
const SEPARATORS: [&str; 6] = ["", ",", ";", "\\", "!", "TO"];

/// Places in the ROM the debugger asks about before each instruction.
#[derive(Clone, Copy, Default)]
pub struct Hooks {
    pub statement: Option<u32>,
    pub error: Option<u32>,
}
impl Hooks {
    pub fn find(rom: &Arc<Vec<u8>>) -> Hooks {
        let one = |f: &dyn Fn(&[u8]) -> bool| rom.windows(12).step_by(2).position(f).map(|i| 2 * i as u32);
        Hooks {
            // TST.B BV_UPROC(A6), BPL.S: asking for a program's own trace, at the first token of a statement.
            statement: one(&|w| w[..5] == [0x4A, 0x2E, 0x00, 0x7C, 0x6A]),
            // MOVEQ #-1,D1; CMP.L D1,D0; BEQ.S; BSR.S; MOVE.W BV_LINUM(A6): a statement's come back with an error in D0.
            error: one(&|w| w[..5] == [0x72, 0xFF, 0xB0, 0x81, 0x67] && w[6] == 0x61 && w[8..12] == [0x3D, 0x6E, 0x00, 0x68]),
        }
    }
}

/// SuperBASIC's numbers: a 12-bit exponent and a 32-bit mantissa.
fn float(exponent: u16, mantissa: u32) -> f64 {
    mantissa as i32 as f64 * 2f64.powi((exponent as i32 & 0xFFF) - 0x81F)
}
/// As PRINT has it: seven figures, and an exponent if it's big or small.
pub fn number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let s = format!("{:.6e}", v.abs());
    let (m, e) = s.split_once('e').unwrap();
    let digits: String = m.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0');
    let e: i32 = e.parse().unwrap_or(0);
    let sign = if v < 0.0 { "-" } else { "" };
    let body = if (-1..6).contains(&e) {
        let whole = (e + 1) as usize;
        if digits.len() <= whole { format!("{digits:0<whole$}") } else { format!("{}.{}", &digits[..whole], &digits[whole..]) }
    } else {
        format!("{}{}{}e{e}", &digits[..1], if digits.len() > 1 { "." } else { "" }, &digits[1..])
    };
    format!("{sign}{body}")
}

impl Bus {
    /// SuperBASIC's variables, if it's going and they make sense.
    pub fn basic(&self) -> Option<u32> {
        let a6 = self.long(self.system()? + 0x10).wrapping_add(0x68);
        let top = self.ram_top as u32;
        if a6 < RAM as u32 || a6 >= top || a6 & 1 != 0 {
            return None;
        }
        let ok = (0..8).all(|i| {
            let (from, to) = (self.long(a6 + 8 * i), self.long(a6 + 8 * i + 4));
            from <= to && to < top - a6
        });
        (ok && self.long(a6 + PROGRAM) >= 0x100).then_some(a6)
    }
    fn table(&self, a6: u32, which: u32) -> (u32, u32) {
        (a6 + self.long(a6 + which), a6 + self.long(a6 + which + 4))
    }
    /// SuperBASIC's waiting for someone to type a line.
    pub fn at_prompt(&self) -> bool {
        let Some(sv) = self.system() else { return false };
        let Some(a6) = self.basic() else { return false };
        let status = self.word(self.long(sv + 0x10) + 0x14) as i16;
        self.long(a6 + NAME_LIST) > 0x100 && self.long(a6 + COMMANDS) == 0 && status < 0 && self.running().is_none()
    }
    /// The line of the program it's running.
    pub fn running(&self) -> Option<u32> {
        let a6 = self.basic()?;
        let line = self.word(a6 + LINE_NUMBER) as u32;
        // (The next line to go to is -1 once it's stopped, whyever that was.)
        (self.peek((a6 + SINGLE) as usize) == 0 && self.peek((a6 + GOING) as usize) & 0x80 != 0 && line != 0 && self.word(a6 + NEXT) != 0xFFFF).then_some(line)
    }
    pub fn statement(&self) -> Option<Statement> {
        let a6 = self.basic()?;
        let line = self.word(a6 + LINE_NUMBER) as u32;
        (self.peek((a6 + SINGLE) as usize) == 0 && line != 0).then(|| Statement { line, number: self.peek((a6 + STATEMENT) as usize) as u32 })
    }
    /// How many procedures, functions and GO SUBs it's in: they're on a stack of their own, 8 bytes each, or 24 with parameters.
    pub fn returns(&self) -> u32 {
        let Some(a6) = self.basic() else { return 0 };
        let (from, mut at) = self.table(a6, RETURNS);
        let mut n = 0;
        while at >= from + 8 && n < 10_000 {
            at -= if self.peek(at as usize - 8) == 0 { 8 } else { 24 };
            n += 1;
        }
        n
    }

    fn name(&self, a6: u32, entry: u32) -> Option<String> {
        let (list, end) = self.table(a6, NAME_LIST);
        let at = list + self.word(entry + 2) as u32;
        if self.word(entry + 2) & 0x8000 != 0 || at >= end {
            return None;
        }
        Some((1..=self.peek(at as usize) as u32).map(|i| character(self.peek((at + i) as usize))).collect())
    }

    /// A line of tokens as text, from its line number: and where it ends.
    fn line(&self, a6: u32, mut at: u32, end: u32) -> (String, u32) {
        let mut out = String::new();
        let (names, last) = self.table(a6, NAMES);
        let text = |at: u32, n: u32| (0..n).map(|i| character(self.peek((at + i) as usize))).collect::<String>();
        while at < end {
            let w = self.word(at);
            let (kind, n) = (w >> 8, w as usize & 0xFF);
            let second = self.word(at + 2);
            let pick = |t: &[&str]| t.get(n).copied().unwrap_or("?").to_string();
            let mut size = 2;
            if kind >= 0xF0 {
                out += &number(float(w & 0xFFF, self.long(at + 2)));
                at += 6;
                continue;
            }
            match kind {
                0x80 => out.extend(std::iter::repeat_n(' ', n)),
                0x81 => {
                    out += &pick(&KEYWORDS);
                    if second != 0x840A {
                        out.push(' ');
                    }
                }
                0x84 if n == 10 => return (out, at + 2),
                0x84 => out += &pick(&SYMBOLS),
                0x85 => out += &pick(&OPERATORS),
                0x86 => out += &pick(&MONADIC),
                0x88 => {
                    let e = names + 8 * second as u32;
                    out += &(if e < last { self.name(a6, e) } else { None }).unwrap_or("?".into());
                    size = 4;
                }
                0x89 => out += &(n as u8 as i8).to_string(),
                0x8A => {
                    out += &(second as i16).to_string();
                    size = 4;
                }
                0x8B | 0x8C => {
                    let q = if kind == 0x8B { (n as u8 as char).to_string() } else { String::new() };
                    out += &format!("{q}{}{q}", text(at + 4, second as u32));
                    size = 4 + ((second as u32 + 1) & !1);
                }
                0x8D => size = 4,
                0x8E => out += &pick(&SEPARATORS),
                0x82 | 0x83 | 0x87 => size = 4,
                _ => {}
            }
            at += size;
        }
        (out, end)
    }

    pub fn listing(&self) -> Vec<BasicLine> {
        let Some(a6) = self.basic() else { return vec![] };
        let (mut at, end) = self.table(a6, PROGRAM);
        let mut out = vec![];
        while at + 6 <= end && self.word(at + 2) == 0x8D00 && out.len() < 32_768 {
            let number = self.word(at + 4) as u32;
            let (text, next) = self.line(a6, at + 6, end);
            out.push(BasicLine { number, address: at + 2, text });
            at = next;
        }
        out
    }

    pub fn variables(&self) -> Vec<Variable> {
        let Some(a6) = self.basic() else { return vec![] };
        let (names, end) = self.table(a6, NAMES);
        let (values, top) = self.table(a6, VALUES);
        let mut out = vec![];
        for e in (names..end).step_by(8) {
            let (kind, sort) = (self.peek(e as usize), self.peek(e as usize + 1) & 15);
            let offset = self.long(e + 4);
            if !matches!(kind, 2 | 3 | 7) || offset as i32 <= -1 || values + offset >= top {
                continue;
            }
            let Some(name) = self.name(a6, e) else { continue };
            let at = values + offset;
            let (value, address, what) = if kind == 3 {
                let (data, value) = self.array(values, top, at, sort);
                (value, data, ["substring array", "string array", "array", "integer array"][sort as usize & 3])
            } else {
                (self.value(at, sort, top), at, if kind == 7 { "loop" } else { ["string", "string", "number", "integer"][sort as usize & 3] })
            };
            out.push(Variable { name, value, address, kind: what });
        }
        out.sort_by_key(|v| v.name.to_lowercase());
        out
    }
    fn value(&self, at: u32, sort: u8, top: u32) -> String {
        match sort {
            2 => number(float(self.word(at), self.long(at + 2))),
            3 => (self.word(at) as i16).to_string(),
            _ => {
                let n = (self.word(at) as u32).min(top.saturating_sub(at + 2));
                let s: String = (0..n.min(1000)).map(|i| character(self.peek((at + 2 + i) as usize))).collect();
                format!("\"{s}\"")
            }
        }
    }
    /// An array's size, and what it starts with. Its descriptor has where the elements are, and each dimension's limit and step.
    fn array(&self, values: u32, top: u32, at: u32, sort: u8) -> (u32, String) {
        let (data, n) = (values + self.long(at), self.word(at + 4) as u32);
        if n == 0 || n > 32 || data >= top {
            return (at, "?".into());
        }
        let limits: Vec<u32> = (0..n).map(|i| self.word(at + 6 + 4 * i) as u32).collect();
        let size = format!("({})", limits.iter().map(u32::to_string).collect::<Vec<_>>().join(","));
        // (The last of a string array's dimensions is how long its strings can be.)
        let (each, count) = match sort {
            2 => (6, limits.iter().map(|l| *l as u64 + 1).product::<u64>()),
            3 => (2, limits.iter().map(|l| *l as u64 + 1).product()),
            _ => ((limits[n as usize - 1] + 3) & !1, limits[..n as usize - 1].iter().map(|l| *l as u64 + 1).product()),
        };
        let shown = (count as u32).min(12);
        let l: Vec<String> = (0..shown).map(|i| data + i * each).take_while(|a| a + each <= top).map(|a| self.value(a, sort, top)).collect();
        (data, format!("{size} {}{}", l.join(", "), if count > shown as u64 { "…" } else { "" }))
    }
}
