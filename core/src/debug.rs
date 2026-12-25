//! The debugger: breakpoints of every sort, stepping, tracing and profiling.
//! None of it changes what the machine does, only when it stops.

use crate::expr::{self, Scope};
use crate::computer::{Access, Computer, Stop, Watch, WATCH_READ, WATCH_WRITE};
use crate::symbols::Symbols;
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Execute,
    Read,
    Write,
    Access,
    /// A port's read or written. `length` is which of its address bits have to match.
    In,
    Out,
    /// The CPU takes an interrupt.
    Interrupt,
    /// BASIC gets to a line; `address` is its number.
    Basic,
    /// BASIC's about to report an error.
    Error,
}
pub const KINDS: [(&str, Kind); 9] = [
    ("execute", Kind::Execute), ("read", Kind::Read), ("write", Kind::Write), ("access", Kind::Access),
    ("in", Kind::In), ("out", Kind::Out), ("interrupt", Kind::Interrupt), ("basic", Kind::Basic), ("basic_error", Kind::Error),
];

#[derive(Clone, Debug)]
pub struct Breakpoint {
    pub id: u32,
    pub kind: Kind,
    pub address: u32,
    pub length: u32,
    /// Only when this is true (if it isn't empty).
    pub condition: String,
    /// Write this to the log, and carry on.
    pub log: String,
    /// Let it pass this many times first.
    pub ignore: u32,
    pub hits: u32,
    pub enabled: bool,
}

/// What a step is waiting for.
#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    Instructions(u64),
    /// An address, with the stack at least this high (so not in a deeper call).
    At { pc: u32, sp: u32 },
    /// The stack above this: the call's returned.
    Out(u32),
    Frame(u64),
    /// A line of the picture, after a time.
    Scanline(u32, u64),
    Interrupt(u64),
    /// Another source line: `over` stays out of calls; `away` is where a call being stepped over returns to.
    Line { file: String, line: u32, over: bool, away: Option<(u32, u32)> },
    /// Another statement of BASIC no deeper in subroutines than this, or that it's finished.
    Basic { depth: u32 },
}

#[derive(Clone, Debug, Default)]
pub struct Reason {
    /// "breakpoint" or "step".
    pub kind: String,
    pub text: String,
    pub breakpoint: Option<u32>,
}

pub struct Traced {
    pub pc: u32,
    pub op: [u8; 10],
    pub text: String,
    pub length: u8,
    pub at: u64,
    /// The registers after it.
    pub registers: String,
}

pub struct LogLine {
    pub number: u64,
    pub at: u64,
    pub text: String,
}

pub struct Debugger {
    pub breakpoints: Vec<Breakpoint>,
    next_id: u32,
    /// Addresses with an execution breakpoint.
    marked: Vec<u64>,
    any_execute: bool,
    any_interrupt: bool,
    any_basic: bool,
    any_error: bool,
    pub goal: Option<Goal>,
    pub reason: Option<Reason>,
    /// Don't stop at the instruction execution's resuming from (the time it was at).
    pub pass: u64,
    pub trace_on: bool,
    pub trace: VecDeque<Traced>,
    pub trace_size: usize,
    /// T states spent on, and times through, each address.
    pub profile_on: bool,
    pub cycles: Vec<u64>,
    pub counts: Vec<u32>,
    pub log: VecDeque<LogLine>,
    pub log_total: u64,
}

impl Default for Debugger {
    fn default() -> Self {
        Debugger {
            breakpoints: vec![], next_id: 1, marked: vec![], any_execute: false, any_interrupt: false, any_basic: false, any_error: false, goal: None, reason: None,
            pass: u64::MAX, trace_on: false, trace: VecDeque::new(), trace_size: 1 << 16, profile_on: false, cycles: vec![], counts: vec![], log: VecDeque::new(), log_total: 0,
        }
    }
}

/// Registers, symbols and memory, for expressions.
pub struct View<'a> {
    pub c: &'a dyn Computer,
    pub symbols: &'a Symbols,
}
impl Scope for View<'_> {
    fn name(&self, n: &str) -> Option<i64> {
        // (A program's own “line” or “frame” comes before the machine's; its registers come before anything.)
        let own = if n.len() > 2 { self.symbols.address(n) } else { None };
        own.or_else(|| self.c.register(n)).map(i64::from).or_else(|| self.symbols.address(n).map(i64::from))
    }
    fn read(&self, a: u32, bytes: u32) -> u32 {
        // (The QL has its numbers the other way round.)
        let big = self.c.address_space() > 0x10000;
        (0..bytes).fold(0, |v, i| v | (self.c.peek(a.wrapping_add(i)) as u32) << (8 * if big { bytes - 1 - i } else { i }))
    }
}

impl Debugger {
    pub fn add(&mut self, kind: Kind, address: u32, length: u32) -> &mut Breakpoint {
        let id = self.next_id;
        self.next_id += 1;
        self.breakpoints.push(Breakpoint { id, kind, address, length: length.max(1), condition: String::new(), log: String::new(), ignore: 0, hits: 0, enabled: true });
        self.breakpoints.last_mut().unwrap()
    }

    /// Call after changing the breakpoints.
    pub fn refresh(&mut self, c: &mut dyn Computer) {
        let space = c.address_space();
        self.marked = vec![0; space as usize / 64];
        (self.any_execute, self.any_interrupt, self.any_basic, self.any_error) = (false, false, false, false);
        let mut w = Watch { marks: vec![0; space as usize], io: false, hits: vec![] };
        let mut any = false;
        for b in self.breakpoints.iter().filter(|b| b.enabled) {
            let bits = match b.kind {
                Kind::Execute => {
                    self.any_execute = true;
                    for a in b.address..b.address.saturating_add(b.length).min(space) {
                        self.marked[a as usize / 64] |= 1 << (a % 64);
                    }
                    continue;
                }
                Kind::Interrupt => {
                    self.any_interrupt = true;
                    continue;
                }
                Kind::Basic => {
                    self.any_basic = true;
                    continue;
                }
                Kind::Error => {
                    self.any_error = true;
                    continue;
                }
                Kind::In | Kind::Out => {
                    (w.io, any) = (true, true);
                    continue;
                }
                Kind::Read => WATCH_READ,
                Kind::Write => WATCH_WRITE,
                Kind::Access => WATCH_READ | WATCH_WRITE,
            };
            any = true;
            for a in b.address..b.address.saturating_add(b.length).min(space) {
                w.marks[a as usize] |= bits;
            }
        }
        *c.watch() = any.then(|| Box::new(w));
    }

    pub fn active(&self, c: &mut dyn Computer) -> bool {
        self.any_execute || self.any_interrupt || self.any_basic || self.any_error || c.watch().is_some() || self.goal.is_some() || self.trace_on || self.profile_on
    }

    pub fn set_profile(&mut self, on: bool, space: u32) {
        self.profile_on = on;
        if on && self.cycles.len() != space as usize {
            self.clear_profile(space);
        }
    }
    pub fn clear_profile(&mut self, space: u32) {
        self.cycles = vec![0; space as usize];
        self.counts = vec![0; space as usize];
    }

    pub fn write_log(&mut self, at: u64, text: String) {
        self.log_total += 1;
        self.log.push_back(LogLine { number: self.log_total, at, text });
        if self.log.len() > 10_000 {
            self.log.pop_front();
        }
    }

    /// `Computer::run`, watching.
    pub fn run(&mut self, c: &mut dyn Computer, target: u64, frame: bool, symbols: &Symbols) -> Stop {
        self.reason = None;
        while c.now() < target {
            if c.now() != self.pass {
                if let Some(r) = self.before(c, symbols) {
                    self.reason = Some(r);
                    self.goal = None;
                    return Stop::Debugger;
                }
            }
            if self.step(c, symbols) {
                self.goal = None;
                return Stop::Debugger;
            }
            if c.picture().ready {
                c.picture_mut().ready = false;
                if matches!(self.goal, Some(Goal::Frame(n)) if c.picture().number >= n) {
                    return self.reached("a frame");
                }
                if frame {
                    return Stop::Frame;
                }
            }
            if matches!(self.goal, Some(Goal::Scanline(line, after)) if c.now() > after && c.scanline() == line) {
                return self.reached("a scanline");
            }
        }
        Stop::Done
    }

    fn reached(&mut self, what: &str) -> Stop {
        self.goal = None;
        self.reason = Some(stepped(&format!("Stepped to {what}.")));
        Stop::Debugger
    }

    /// One instruction, recorded. True if something in it should stop the machine.
    fn step(&mut self, c: &mut dyn Computer, symbols: &Symbols) -> bool {
        let (pc, at, sp) = (c.pc(), c.now(), c.sp());
        let interrupts = c.interrupts();
        // (Looked at first: it might change itself.)
        let looking = self.trace_on || matches!(self.goal, Some(Goal::Line { over: true, away: None, .. }));
        let i = looking.then(|| c.instruction(pc, &|a| symbols.exact(a).map(String::from)));
        c.step();
        let ran = c.interrupts() == interrupts;
        if self.profile_on && ran {
            let pc = pc as usize & (self.cycles.len() - 1);
            self.cycles[pc as usize] += c.now() - at;
            self.counts[pc as usize] = self.counts[pc as usize].saturating_add(1);
        }
        if self.trace_on && ran {
            if self.trace.len() >= self.trace_size {
                self.trace.pop_front();
            }
            if let Some(i) = &i {
                let mut op = [0; 10];
                let n = i.bytes.len().min(10);
                op[..n].copy_from_slice(&i.bytes[..n]);
                self.trace.push_back(Traced { pc, op, text: i.text.clone(), length: n as u8, at, registers: c.trace_line() });
            }
        }
        if c.watch().as_ref().is_some_and(|w| !w.hits.is_empty()) {
            let hits = std::mem::take(&mut c.watch().as_mut().unwrap().hits);
            for h in hits {
                if let Some(r) = self.watched(c, symbols, pc, &h) {
                    self.reason = Some(r);
                    return true;
                }
            }
        }
        if self.any_interrupt && !ran {
            for n in 0..self.breakpoints.len() {
                if self.breakpoints[n].enabled && self.breakpoints[n].kind == Kind::Interrupt {
                    if let Some(r) = self.hit(n, c, symbols, &format!("Interrupted {}", symbols.name(pc))) {
                        self.reason = Some(r);
                        return true;
                    }
                }
            }
        }
        match &mut self.goal {
            Some(Goal::Instructions(n)) => {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    self.reason = Some(stepped("Stepped."));
                    return true;
                }
            }
            Some(Goal::Out(slot)) if ran && c.sp() > *slot => {
                self.reason = Some(stepped("Stepped out."));
                return true;
            }
            Some(Goal::Interrupt(n)) if c.interrupts() > *n => {
                self.reason = Some(stepped("Stepped to an interrupt."));
                return true;
            }
            Some(Goal::Line { over: true, away: away @ None, .. }) if ran => {
                if let Some(i) = i.filter(|i| i.is_call && c.pc() != pc + i.bytes.len() as u32) {
                    *away = Some((pc + i.bytes.len() as u32, sp));
                }
            }
            _ => {}
        }
        false
    }

    /// Whether to stop before the instruction at PC.
    #[inline(always)]
    fn before(&mut self, c: &mut dyn Computer, symbols: &Symbols) -> Option<Reason> {
        let pc = c.pc();
        match &mut self.goal {
            Some(Goal::At { pc: to, sp }) if pc == *to && c.sp() >= *sp => return Some(stepped("Stepped.")),
            Some(Goal::Line { file, line, away, .. }) => {
                if away.is_some_and(|(to, sp)| pc == to && c.sp() >= sp) {
                    *away = None;
                }
                if away.is_none() && symbols.line(pc).is_some_and(|(f, l)| l != *line || f != file) {
                    return Some(stepped("Stepped."));
                }
            }
            Some(Goal::Basic { depth }) => {
                if let Some(t) = c.statement() {
                    if c.basic_depth() <= *depth {
                        return Some(stepped(&format!("Stepped to {}.", statement(&t))));
                    }
                } else if c.basic_line().is_none() {
                    return Some(stepped("The program’s finished."));
                }
            }
            _ => {}
        }
        if self.any_basic {
            if let Some(l) = c.statement().filter(|t| t.number == 1).map(|t| t.line) {
                for n in 0..self.breakpoints.len() {
                    let b = &self.breakpoints[n];
                    if b.enabled && b.kind == Kind::Basic && b.address == l {
                        if let Some(r) = self.hit(n, c, symbols, &format!("Reached line {l}")) {
                            return Some(r);
                        }
                    }
                }
            }
        }
        if self.any_error {
            if let Some(e) = c.basic_error() {
                for n in 0..self.breakpoints.len() {
                    if self.breakpoints[n].enabled && self.breakpoints[n].kind == Kind::Error {
                        let text = format!("{e}{}", c.basic_line().map_or(String::new(), |l| format!(", in line {l}")));
                        if let Some(r) = self.hit(n, c, symbols, &text) {
                            return Some(r);
                        }
                    }
                }
            }
        }
        if self.any_execute && self.marked.get(pc as usize / 64).is_some_and(|m| m >> (pc % 64) & 1 != 0) {
            for n in 0..self.breakpoints.len() {
                let b = &self.breakpoints[n];
                if b.enabled && b.kind == Kind::Execute && pc.wrapping_sub(b.address) < b.length {
                    if let Some(r) = self.hit(n, c, symbols, &format!("Reached {}", symbols.name(pc))) {
                        return Some(r);
                    }
                }
            }
        }
        None
    }

    fn watched(&mut self, c: &dyn Computer, symbols: &Symbols, pc: u32, h: &Access) -> Option<Reason> {
        for n in 0..self.breakpoints.len() {
            if self.breakpoints[n].enabled && matches(&self.breakpoints[n], h) {
                if let Some(r) = self.hit(n, c, symbols, &tell(c, symbols, pc, h)) {
                    return Some(r);
                }
            }
        }
        None
    }

    /// A breakpoint's been met: whether it stops.
    fn hit(&mut self, n: usize, c: &dyn Computer, symbols: &Symbols, text: &str) -> Option<Reason> {
        let view = View { c, symbols };
        let b = &mut self.breakpoints[n];
        if !b.condition.is_empty() {
            match expr::eval(&b.condition, &view) {
                Ok(0) => return None,
                Ok(_) => {}
                Err(e) => return Some(Reason { kind: "breakpoint".into(), text: format!("{text}, but its condition doesn’t work: {e}"), breakpoint: Some(b.id) }),
            }
        }
        b.hits += 1;
        if b.hits <= b.ignore {
            return None;
        }
        if !b.log.is_empty() {
            let line = expr::format(&b.log, &view);
            self.write_log(c.now(), line);
            return None;
        }
        Some(Reason { kind: "breakpoint".into(), text: text.into(), breakpoint: Some(b.id) })
    }

    /// Whether a plain breakpoint would stop here: for running backwards, so nothing's counted or logged.
    /// `was` is the instruction just run.
    pub fn would_stop(&self, c: &mut dyn Computer, symbols: &Symbols, was: u32) -> Option<(u32, String)> {
        let hits = c.watch().as_mut().map(|w| std::mem::take(&mut w.hits)).unwrap_or_default();
        let c: &dyn Computer = &*c;
        let pc = c.pc();
        let view = View { c, symbols };
        let ok = |b: &Breakpoint| b.enabled && b.log.is_empty() && (b.condition.is_empty() || expr::eval(&b.condition, &view).is_ok_and(|v| v != 0));
        for h in &hits {
            if let Some(b) = self.breakpoints.iter().find(|b| matches(b, h) && ok(b)) {
                return Some((b.id, tell(c, symbols, was, h)));
            }
        }
        if self.any_basic {
            if let Some(l) = c.statement().filter(|t| t.number == 1).map(|t| t.line) {
                if let Some(b) = self.breakpoints.iter().find(|b| b.kind == Kind::Basic && b.address == l && ok(b)) {
                    return Some((b.id, format!("Went back to line {l}")));
                }
            }
        }
        if self.any_error {
            if let Some(e) = c.basic_error() {
                if let Some(b) = self.breakpoints.iter().find(|b| b.kind == Kind::Error && ok(b)) {
                    return Some((b.id, e));
                }
            }
        }
        if self.any_execute && self.marked.get(pc as usize / 64).is_some_and(|m| m >> (pc % 64) & 1 != 0) {
            let here = |b: &&Breakpoint| b.kind == Kind::Execute && pc.wrapping_sub(b.address) < b.length;
            if let Some(b) = self.breakpoints.iter().filter(here).find(|b| ok(b)) {
                return Some((b.id, format!("Went back to {}", symbols.name(pc))));
            }
        }
        None
    }
}

fn stepped(t: &str) -> Reason {
    Reason { kind: "step".into(), text: t.into(), breakpoint: None }
}

fn matches(b: &Breakpoint, h: &Access) -> bool {
    let a = h.address;
    match b.kind {
        Kind::In | Kind::Out if h.io => {
            // (A mask, if it isn't just one.)
            let mask = if b.length <= 1 { 0xFFFF } else { b.length };
            (b.kind == Kind::Out) == h.write && a & mask == b.address & mask
        }
        Kind::Read | Kind::Write | Kind::Access if !h.io => a.wrapping_sub(b.address) < b.length && (b.kind == Kind::Access || (b.kind == Kind::Write) == h.write),
        _ => false,
    }
}

fn tell(c: &dyn Computer, symbols: &Symbols, pc: u32, h: &Access) -> String {
    let from = symbols.name(pc);
    match (h.io, h.write) {
        (true, true) => format!("{from} wrote ${:02X} to port ${:04X} ({})", h.value, h.address, c.port_name(h.address)),
        (true, false) => format!("{from} read ${:02X} from port ${:04X} ({})", h.value, h.address, c.port_name(h.address)),
        (_, true) => format!("{from} wrote ${:02X} to {} (it was ${:02X})", h.value, symbols.name(h.address), h.was),
        _ => format!("{from} read ${:02X} from {}", h.value, symbols.name(h.address)),
    }
}

fn statement(t: &crate::computer::Statement) -> String {
    if t.number > 1 { format!("line {}, statement {}", t.line, t.number) } else { format!("line {}", t.line) }
}
