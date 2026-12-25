//! The Z80's registers by name, for the debugger, whichever machine it's in.

use crate::computer::CallFrame;
use crate::z80::{self, Z80};
use serde_json::{json, Value};

const PAIRS: [(&str, usize, usize); 4] = [("af", z80::A, z80::F), ("bc", z80::B, z80::C), ("de", z80::D, z80::E), ("hl", z80::H, z80::L)];

fn slot(n: &str) -> Option<usize> {
    Some(match n {
        "a" => z80::A, "f" => z80::F, "b" => z80::B, "c" => z80::C, "d" => z80::D, "e" => z80::E, "h" => z80::H, "l" => z80::L,
        _ => return None,
    })
}
fn word(l: u8, h: u8) -> u16 {
    u16::from_le_bytes([l, h])
}

impl Z80 {
    pub fn named(&self, n: &str) -> Option<u32> {
        let l = n.to_lowercase();
        let (l, set) = match l.strip_suffix('\'') {
            Some(l) => (l, &self.alt),
            None => (l.as_str(), &self.r),
        };
        if let Some(i) = slot(l) {
            return Some(set[i] as u32);
        }
        if let Some(p) = PAIRS.iter().find(|p| p.0 == l) {
            return Some(word(set[p.2], set[p.1]) as u32);
        }
        if n.ends_with('\'') {
            return None;
        }
        let flag = |b: u8| (self.r[z80::F] & b != 0) as u32;
        Some(match l {
            "ix" => self.ix as u32,
            "iy" => self.iy as u32,
            "ixh" => self.ix as u32 >> 8,
            "ixl" => self.ix as u32 & 255,
            "iyh" => self.iy as u32 >> 8,
            "iyl" => self.iy as u32 & 255,
            "sp" => self.sp as u32,
            "pc" | "$" => self.pc as u32,
            "i" => self.i as u32,
            "r" => self.refresh as u32,
            "im" => self.im as u32,
            "iff" => self.iff1 as u32,
            "carry" => flag(z80::CF),
            "zero" => flag(z80::ZF),
            "sign" => flag(z80::SF),
            "parity" => flag(z80::PF),
            _ => return None,
        })
    }
    pub fn set_named(&mut self, n: &str, v: u32) -> bool {
        let l = n.to_lowercase();
        let (l, set) = match l.strip_suffix('\'') {
            Some(l) => (l, &mut self.alt),
            None => (l.as_str(), &mut self.r),
        };
        if let Some(i) = slot(l) {
            set[i] = v as u8;
        } else if let Some(p) = PAIRS.iter().find(|p| p.0 == l) {
            (set[p.1], set[p.2]) = ((v >> 8) as u8, v as u8);
        } else {
            match l {
                "ix" => self.ix = v as u16,
                "iy" => self.iy = v as u16,
                "sp" => self.sp = v as u16,
                "pc" => (self.pc, self.halted) = (v as u16, false),
                "i" => self.i = v as u8,
                "r" => self.refresh = v as u8,
                "im" => self.im = v.min(2) as u8,
                "iff" => (self.iff1, self.iff2) = (v != 0, v != 0),
                _ => return false,
            }
        }
        true
    }
    pub fn describe(&self) -> Value {
        let f = self.r[z80::F];
        let flags: String = [(z80::SF, 'S'), (z80::ZF, 'Z'), (z80::YF, 'Y'), (z80::HF, 'H'), (z80::XF, 'X'), (z80::PF, 'P'), (z80::NF, 'N'), (z80::CF, 'C')].iter().map(|(b, n)| if f & b != 0 { *n } else { '·' }).collect();
        let alt = |n: usize| word(self.alt[PAIRS[n].2], self.alt[PAIRS[n].1]);
        json!({
            "af": self.af(), "bc": self.bc(), "de": self.de(), "hl": self.hl(), "ix": self.ix, "iy": self.iy, "sp": self.sp, "pc": self.pc,
            "af'": alt(0), "bc'": alt(1), "de'": alt(2), "hl'": alt(3),
            "i": self.i, "r": self.refresh, "im": self.im, "iff": self.iff1, "halted": self.halted, "flags": flags,
        })
    }
    pub fn trace_line(&self) -> String {
        format!("AF={:04X} BC={:04X} DE={:04X} HL={:04X} IX={:04X} IY={:04X} SP={:04X}", self.af(), self.bc(), self.de(), self.hl(), self.ix, self.iy, self.sp)
    }
    /// The calls that led here: words on the stack that have a call just before where they point.
    pub fn call_stack(&self, peek: &dyn Fn(u16) -> u8) -> Vec<CallFrame> {
        let at = |a: u16| word(peek(a), peek(a.wrapping_add(1)));
        let mut out = vec![CallFrame { pc: self.pc as u32, sp: self.sp as u32, function: 0 }];
        let mut sp = self.sp;
        for _ in 0..256 {
            if sp >= 0xFFFE || out.len() > 40 {
                break;
            }
            let ret = at(sp);
            let (op, rst) = (peek(ret.wrapping_sub(3)), peek(ret.wrapping_sub(1)));
            let called = if ret > 3 && (op == 0xCD || op & 0xC7 == 0xC4) {
                Some((3, at(ret.wrapping_sub(2))))
            } else if ret > 1 && rst & 0xC7 == 0xC7 && rst != 0xFF {
                Some((1, (rst & 0x38) as u16))
            } else {
                None
            };
            if let Some((n, function)) = called {
                out.last_mut().unwrap().function = function as u32;
                out.push(CallFrame { pc: ret.wrapping_sub(n) as u32, sp: sp as u32, function: 0 });
            }
            sp = sp.wrapping_add(2);
        }
        out
    }
}
