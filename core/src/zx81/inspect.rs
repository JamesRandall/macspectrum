//! What the debugger and people see of it.

use super::bus::HZ;
use super::tapes::Program;
use super::Zx81;
use crate::computer::{CallFrame, Computer};
use crate::z80::{self, Z80};
use serde_json::{json, Value};

const PAIRS: [(&str, usize, usize); 4] = [("bc", z80::B, z80::C), ("de", z80::D, z80::E), ("hl", z80::H, z80::L), ("af", z80::A, z80::F)];
const FLAGS: [(u8, char); 8] = [(z80::SF, 'S'), (z80::ZF, 'Z'), (z80::YF, 'Y'), (z80::HF, 'H'), (z80::XF, 'X'), (z80::PF, 'P'), (z80::NF, 'N'), (z80::CF, 'C')];

fn slot(n: &str) -> Option<usize> {
    ["b", "c", "d", "e", "h", "l", "f", "a"].iter().position(|r| *r == n)
}

pub fn register(c: &Zx81, n: &str) -> Option<u32> {
    let l = n.to_lowercase();
    let (l, set) = match l.strip_suffix('\'') {
        Some(l) => (l, &c.cpu.alt),
        None => (l.as_str(), &c.cpu.r),
    };
    if let Some(i) = slot(l) {
        return Some(set[i] as u32);
    }
    if let Some(p) = PAIRS.iter().find(|p| p.0 == l) {
        return Some((set[p.1] as u32) << 8 | set[p.2] as u32);
    }
    if n.ends_with('\'') {
        return None;
    }
    let (z, b) = (&c.cpu, &c.bus);
    let flag = |b: u8| (z.r[z80::F] & b != 0) as u32;
    Some(match l {
        "ix" => z.ix as u32,
        "iy" => z.iy as u32,
        "ixh" => z.ix as u32 >> 8,
        "ixl" => z.ix as u32 & 255,
        "iyh" => z.iy as u32 >> 8,
        "iyl" => z.iy as u32 & 255,
        "sp" => z.sp as u32,
        "pc" | "$" => z.pc as u32,
        "i" => z.i as u32,
        "r" => z.refresh as u32,
        "im" => z.im as u32,
        "iff" | "iff1" => z.iff1 as u32,
        "iff2" => z.iff2 as u32,
        "carry" => flag(z80::CF),
        "zero" => flag(z80::ZF),
        "sign" => flag(z80::SF),
        "parity" => flag(z80::PF),
        "frame" => b.picture.number as u32,
        "scanline" => b.line,
        "cycles" => b.now as u32,
        "nmi" => b.nmi_on as u32,
        "vsync" => b.vsync as u32,
        "row" => b.row as u32,
        "line" => c.basic_line().unwrap_or(0),
        _ => return None,
    })
}

pub fn set_register(z: &mut Z80, n: &str, v: u32) -> bool {
    let l = n.to_lowercase();
    let (l, set) = match l.strip_suffix('\'') {
        Some(l) => (l, &mut z.alt),
        None => (l.as_str(), &mut z.r),
    };
    if let Some(i) = slot(l) {
        set[i] = v as u8;
    } else if let Some(p) = PAIRS.iter().find(|p| p.0 == l) {
        (set[p.1], set[p.2]) = ((v >> 8) as u8, v as u8);
    } else {
        match l {
            _ if n.ends_with('\'') => return false,
            "ix" => z.ix = v as u16,
            "iy" => z.iy = v as u16,
            "sp" => z.sp = v as u16,
            "pc" => (z.pc, z.halted) = (v as u16, false),
            "i" => z.i = v as u8,
            "r" => z.refresh = v as u8,
            "im" => z.im = v.min(2) as u8,
            "iff" | "iff1" => (z.iff1, z.iff2) = (v != 0, v != 0),
            "iff2" => z.iff2 = v != 0,
            _ => return false,
        }
    }
    true
}

pub fn registers(z: &Z80) -> Value {
    let f = z.r[z80::F];
    let flags: String = FLAGS.iter().map(|(b, n)| if f & b != 0 { *n } else { '·' }).collect();
    json!({
        "af": z.af(), "bc": z.bc(), "de": z.de(), "hl": z.hl(), "ix": z.ix, "iy": z.iy, "sp": z.sp, "pc": z.pc,
        "af'": z.alt_pair(z80::A), "bc'": z.alt_pair(z80::B), "de'": z.alt_pair(z80::D), "hl'": z.alt_pair(z80::H),
        "i": z.i, "r": z.refresh, "im": z.im, "iff": z.iff1, "halted": z.halted, "flags": flags,
    })
}

/// The stack, for what looks like calls' return addresses.
pub fn call_stack(c: &Zx81) -> Vec<CallFrame> {
    let b = &c.bus;
    let mut out = vec![CallFrame { pc: c.cpu.pc as u32, sp: c.cpu.sp as u32, function: 0 }];
    let top = 0x4000 + b.fitted.ram.min(48) as u32 * 1024;
    let mut sp = c.cpu.sp;
    for _ in 0..256 {
        if sp as u32 + 1 >= top && (c.cpu.sp as u32) < top || sp >= 0xFFFE || out.len() > 40 {
            break;
        }
        let ret = b.word(sp);
        let (op, rst) = (b.peek(ret.wrapping_sub(3)), b.peek(ret.wrapping_sub(1)));
        let called = if ret > 3 && (op == 0xCD || op & 0xC7 == 0xC4) {
            Some((3, b.word(ret.wrapping_sub(2))))
        } else if ret > 1 && rst & 0xC7 == 0xC7 && rst != 0xFF {
            Some((1, (rst & 0x38) as u16))
        } else {
            None
        };
        if let Some((n, function)) = called {
            out.last_mut().unwrap().function = function as u32;
            out.push(CallFrame { pc: ret.wrapping_sub(n) as u32, sp: sp as u32, function: 0 });
        }
        // (Things are pushed in pairs.)
        sp = sp.wrapping_add(2);
    }
    out
}

pub fn port_name(c: &Zx81, port: u16) -> String {
    let f = &c.bus.fitted;
    if f.printer && port & 4 == 0 {
        return "ZX Printer".into();
    }
    if f.zonx && matches!(port & 0xEF, 0xCF | 0x0F) {
        return if port & 0xEF == 0xCF { "ZON X-81: register" } else { "ZON X-81: data" }.into();
    }
    match (port & 3, c.bus.zx80) {
        (0 | 2, true) => "Keyboard and tape; reading starts VSYNC, writing ends it",
        (0 | 2, _) => "Keyboard and tape; writing turns NMIs on",
        (1, false) => "Writing turns NMIs off",
        _ => "Writing ends VSYNC",
    }.into()
}

pub fn hardware(c: &Zx81) -> Value {
    let b = &c.bus;
    let mode = if b.waiting || b.nmi_on { "Showing a picture" } else { "Computing" };
    let mut v = json!({
        "Picture": {
            "Doing": mode, "Lines from NMIs (SLOW)": b.nmi_on, "Line": b.line, "Line of a character": b.row, "HSYNC": b.hsync, "VSYNC": b.vsync, "Frames": b.picture.number,
            "Patterns from": format!("${:04X}", (c.cpu.i as u32) << 8), "Rate": if b.sixty { "60 Hz" } else { "50 Hz" },
        },
        "Memory": {"RAM": format!("{}K", b.fitted.ram), "ROM": if c.rom_file.is_empty() { &c.rom } else { &c.rom_file }},
        "Keyboard": {"Waiting for a key": b.waiting, "Rows": (0..8).map(|r| format!("{:05b}", (b.input[r] | b.typist.rows[r]) & 31)).collect::<Vec<_>>().join(" ")},
        "Tape": {"In": b.deck.tape.is_some(), "Running": b.deck.running(), "Seconds": b.deck.at as f64 / HZ as f64, "Listening": b.listening, "Saving": b.saving, "MIC": b.deck.output(), "EAR": b.deck.level},
        "BASIC": {
            "Line": c.basic_line(), "Subroutines deep": c.basic_depth(), "Program": format!("${:04X}", b.basic.program()),
            "Variables": format!("${:04X}", b.word(if b.basic.zx80 { 0x4008 } else { 0x4010 })), "Display": format!("${:04X}", b.word(0x400C)),
        },
    });
    if b.fitted.printer {
        v["ZX Printer"] = json!({"Motor": b.printer.on, "Burning": b.printer.burning, "Rows printed": b.printed.total});
    }
    if b.fitted.zonx {
        let r = &b.psg.regs;
        v["ZON X-81"] = json!({
            "Register": b.psg.selected, "Periods": [b.psg.period(0), b.psg.period(1), b.psg.period(2)], "Volumes": [r[8] & 31, r[9] & 31, r[10] & 31],
            "Noise": r[6], "Mixer": format!("{:06b}", r[7] & 63), "Envelope": b.psg.envelope(), "Shape": r[13],
        });
    }
    v
}

/// What's in a file of this family's own kinds, for "look": {"kind", …}. None if it isn't one.
pub fn look(name: &str, data: &[u8]) -> Option<Value> {
    let p = Program::read(name, data)?;
    let t = p.tape(name.into());
    let mut v = crate::session::tape(&t, HZ);
    let letters: String = p.name.iter().map(|c| match c {
        0x1C..=0x25 => (c - 0x1C + b'0') as char,
        0x26..=0x3F => (c - 0x26 + b'A') as char,
        _ => ' ',
    }).collect();
    v["kind"] = json!("tape");
    v["files"] = json!([{"name": letters.trim(), "kind": "Program", "length": p.data.len(), "first": p.start(), "seconds": t.blocks.first().map_or(0.0, |b| b.at as f64 / HZ as f64)}]);
    v["startsItself"] = json!(p.starts_itself());
    Some(v)
}
