//! Z80 instructions as text. The assembler reads the same tables backwards.

const R: [&str; 8] = ["b", "c", "d", "e", "h", "l", "(hl)", "a"];
const RP: [&str; 4] = ["bc", "de", "hl", "sp"];
const CC: [&str; 8] = ["nz", "z", "nc", "c", "po", "pe", "p", "m"];
const ALU: [&str; 8] = ["add a,", "adc a,", "sub ", "sbc a,", "and ", "xor ", "or ", "cp "];
const ROT: [&str; 8] = ["rlc", "rrc", "rl", "rr", "sla", "sra", "sll", "srl"];

/// An instruction with `*` for a byte, `@` a word and `~` a relative jump.
pub fn main(op: u8) -> String {
    let (x, y, z) = (op >> 6, op as usize >> 3 & 7, op as usize & 7);
    let (p, q) = (y >> 1, y & 1);
    match (x, z) {
        (0, 0) => match y {
            0 => "nop".into(),
            1 => "ex af,af'".into(),
            2 => "djnz ~".into(),
            3 => "jr ~".into(),
            _ => format!("jr {},~", CC[y - 4]),
        },
        (0, 1) if q == 0 => format!("ld {},@", RP[p]),
        (0, 1) => format!("add hl,{}", RP[p]),
        (0, 2) => ["ld (bc),a", "ld a,(bc)", "ld (de),a", "ld a,(de)", "ld (@),hl", "ld hl,(@)", "ld (@),a", "ld a,(@)"][y].into(),
        (0, 3) => format!("{} {}", ["inc", "dec"][q], RP[p]),
        (0, 4) => format!("inc {}", R[y]),
        (0, 5) => format!("dec {}", R[y]),
        (0, 6) => format!("ld {},*", R[y]),
        (0, _) => ["rlca", "rrca", "rla", "rra", "daa", "cpl", "scf", "ccf"][y].into(),
        (1, _) if op == 0x76 => "halt".into(),
        (1, _) => format!("ld {},{}", R[y], R[z]),
        (2, _) => format!("{}{}", ALU[y], R[z]),
        (_, 0) => format!("ret {}", CC[y]),
        (_, 1) if q == 0 => format!("pop {}", ["bc", "de", "hl", "af"][p]),
        (_, 1) => ["ret", "exx", "jp (hl)", "ld sp,hl"][p].into(),
        (_, 2) => format!("jp {},@", CC[y]),
        (_, 3) => ["jp @", "", "out (*),a", "in a,(*)", "ex (sp),hl", "ex de,hl", "di", "ei"][y].into(),
        (_, 4) => format!("call {},@", CC[y]),
        (_, 5) if q == 0 => format!("push {}", ["bc", "de", "hl", "af"][p]),
        (_, 5) => ["call @", "", "", ""][p].into(),
        (_, 6) => format!("{}*", ALU[y]),
        _ => format!("rst &{:02X}", y * 8),
    }
}

pub fn cb(op: u8) -> String {
    let (y, r) = (op >> 3 & 7, R[op as usize & 7]);
    match op >> 6 {
        0 => format!("{} {r}", ROT[y as usize]),
        x => format!("{} {y},{r}", ["", "bit", "res", "set"][x as usize]),
    }
}

/// Empty if it does nothing.
pub fn ed(op: u8) -> String {
    let (y, z) = (op as usize >> 3 & 7, op as usize & 7);
    let (p, q) = (y >> 1, y & 1);
    match (op >> 6, z) {
        (1, 0) if y == 6 => "in f,(c)".into(),
        (1, 0) => format!("in {},(c)", R[y]),
        (1, 1) if y == 6 => "out (c),0".into(),
        (1, 1) => format!("out (c),{}", R[y]),
        (1, 2) => format!("{} hl,{}", ["sbc", "adc"][q], RP[p]),
        (1, 3) if q == 0 => format!("ld (@),{}", RP[p]),
        (1, 3) => format!("ld {},(@)", RP[p]),
        (1, 4) => "neg".into(),
        (1, 5) => if y == 1 { "reti" } else { "retn" }.into(),
        (1, 6) => format!("im {}", [0, 0, 1, 2, 0, 0, 1, 2][y]),
        (1, _) => ["ld i,a", "ld r,a", "ld a,i", "ld a,r", "rrd", "rld", "", ""][y].into(),
        (2, 0..=3) if y >= 4 => {
            const B: [[&str; 4]; 4] = [["ldi", "cpi", "ini", "outi"], ["ldd", "cpd", "ind", "outd"], ["ldir", "cpir", "inir", "otir"], ["lddr", "cpdr", "indr", "otdr"]];
            B[y - 4][z].into()
        }
        _ => String::new(),
    }
}

/// The same after a DD or FD: `+$` where the displacement goes. None if the prefix changes nothing.
pub fn indexed(op: u8, r: &str) -> Option<String> {
    let t = main(op);
    if op == 0xEB || !t.contains("hl") && !matches!(op, 0x24 | 0x25 | 0x26 | 0x2C | 0x2D | 0x2E | 0x40..=0xBF) {
        return None;
    }
    if op == 0xE9 {
        return Some(format!("jp ({r})"));
    }
    if t.contains("(hl)") {
        return Some(t.replace("(hl)", &format!("({r}+$)")));
    }
    if t.contains("hl") {
        return Some(t.replace("hl", r));
    }
    if !matches!(op, 0x24..=0x2E) && op & 7 != 4 && op & 7 != 5 && !matches!(op & 0xF8, 0x60 | 0x68) || op == 0x76 {
        return None;
    }
    // H and L alone are its halves.
    let (m, o) = t.split_once(' ')?;
    let o: Vec<String> = o.split(',').map(|x| if x == "h" || x == "l" { format!("{r}{x}") } else { x.into() }).collect();
    Some(format!("{m} {}", o.join(",")))
}

pub fn indexed_cb(op: u8, r: &str) -> String {
    let t = cb(op & 0xF8 | 6).replace("(hl)", &format!("({r}+$)"));
    // (The undocumented ones leave the answer in a register too.)
    if op & 7 != 6 && op >> 6 != 1 { format!("{t},{}", R[op as usize & 7]) } else { t }
}

#[derive(Clone, Debug)]
pub struct Instruction {
    pub text: String,
    pub bytes: Vec<u8>,
    /// Where it can jump or call.
    pub target: Option<u32>,
    /// It comes back after going somewhere, or round again.
    pub is_call: bool,
}

pub fn disassemble(at: u16, peek: &dyn Fn(u16) -> u8, name: &dyn Fn(u32) -> Option<String>) -> Instruction {
    let mut bytes = vec![];
    let mut next = || {
        let b = peek(at.wrapping_add(bytes.len() as u16));
        bytes.push(b);
        b
    };
    let mut displacement = 0i8;
    let op = next();
    let t = match op {
        0xCB => cb(next()),
        0xED => {
            let t = ed(next());
            if t.is_empty() { "db ??".into() } else { t }
        }
        0xDD | 0xFD => {
            let r = if op == 0xDD { "ix" } else { "iy" };
            match peek(at.wrapping_add(1)) {
                0xCB => {
                    next();
                    displacement = next() as i8;
                    indexed_cb(next(), r)
                }
                o => match indexed(o, r) {
                    Some(t) => {
                        next();
                        if t.contains('$') {
                            displacement = next() as i8;
                        }
                        t
                    }
                    // Alone, it's a slow NOP.
                    None => format!("db &{op:02X}"),
                },
            }
        }
        _ => main(op),
    };
    let mut target = None;
    let mut text = String::new();
    for c in t.chars() {
        match c {
            '*' => text += &format!("&{:02X}", next()),
            '@' => {
                let v = u16::from_le_bytes([next(), next()]);
                text += &name(v as u32).unwrap_or_else(|| format!("&{v:04X}"));
                if t.starts_with("jp") || t.starts_with("call") {
                    target = Some(v as u32);
                }
            }
            '~' => {
                let d = next() as i8;
                let v = at.wrapping_add(2).wrapping_add(d as u16);
                text += &name(v as u32).unwrap_or_else(|| format!("&{v:04X}"));
                target = Some(v as u32);
            }
            '$' => {
                if displacement < 0 {
                    text.pop();
                    text.push('-');
                }
                text += &displacement.unsigned_abs().to_string();
            }
            c => text.push(c),
        }
    }
    if text == "db ??" {
        text = format!("db &{:02X},&{:02X}", bytes[0], bytes[1]);
    }
    if op & 0xC7 == 0xC7 {
        target = Some((op & 0x38) as u32);
    }
    // (Templates have & where people see $, which means something else in them.)
    let text = text.replace('&', "$");
    let is_call = op == 0xCD || op & 0xC7 == 0xC4 || op & 0xC7 == 0xC7 || op == 0x76 || op == 0x10 || op == 0xED && bytes[1] & 0xF4 == 0xB0;
    Instruction { text, bytes, target, is_call }
}
